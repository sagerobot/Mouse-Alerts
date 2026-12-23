//! Keeps one agent (OMP, or one of `kinds.rs`) running without a terminal. This is a process of its own (a copy of this program, see
//! `omp.rs`), so that the agent goes on working while the app restarts or is replaced.
//!
//! It passes lines between OMP (`--mode rpc-ui`: a line of JSON per message, both ways) and whoever is
//! connected to its pipe, which is the app. Nobody there? Then OMP's lines are dropped, for what was said is
//! in the session's file; only questions that are still open and the end of a turn are kept, and repeated to the next one.

use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

use crate::kinds::Setup;

/// How to start this program as a host: `--host <session> <omp.exe> <folder> [<what else to tell OMP>...]`.
pub const FLAG: &str = "--host";
/// The same for another agent program: `--host-acp <session> <program> <folder> <what `Setup` in `kinds.rs` says>`.
pub const ACP_FLAG: &str = "--host-acp";
pub const PIPE: &str = r"\\.\pipe\mouse-alerts-omp-";
/// What the app sends to end the session.
pub const END: &str = r#"{"type":"host_end"}"#;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// OMP says goodbye to its tools and helpers when it ends.
const LEAVE: Duration = Duration::from_secs(15);
/// How long to wait for someone to tell why OMP ended.
const LINGER: Duration = Duration::from_secs(15);
const ERROR_CHARS: usize = 1000;
/// How often to repeat what is wrong.
const AGAIN: Duration = Duration::from_secs(10 * 60);

pub fn run(mut args: impl Iterator<Item = String>, is_acp: bool) {
    let (Some(session), Some(program), Some(folder)) = (args.next(), args.next(), args.next()) else { return };
    let setup = if is_acp {
        let Some(setup) = args.next().and_then(|s| serde_json::from_str(&s).ok()) else { return };
        Some(setup)
    } else {
        None
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    if let Ok(runtime) = runtime {
        runtime.block_on(host(&session, &program, &folder, args.collect(), setup));
    }
}

/// Where what the app says goes. The agent ends when this does.
enum Agent {
    Omp(ChildStdin),
    Acp(mpsc::UnboundedSender<Vec<u8>>),
}

impl Agent {
    async fn hear(&mut self, line: Vec<u8>) {
        match self {
            Agent::Omp(stdin) => { write(stdin, &line).await; }
            Agent::Acp(to) => { let _ = to.send(line); }
        }
    }
}

/// Questions of OMP that have no answer yet: their ids and lines.
#[derive(Default)]
struct Open(Vec<(String, Vec<u8>)>);

impl Open {
    fn from_omp(&mut self, line: &[u8]) {
        const DIALOGS: [&str; 7] = ["select", "confirm", "input", "editor", "ask", "approval", "questions"];
        if !line.starts_with(br#"{"type":"extension_ui_request""#) {
            return;
        }
        let Ok(asked) = serde_json::from_slice::<Value>(line) else { return };
        let method = asked["method"].as_str().unwrap_or_default();
        if method == "cancel" {
            self.0.retain(|(id, _)| asked["targetId"] != id.as_str());
        } else if let Some(id) = asked["id"].as_str().filter(|_| DIALOGS.contains(&method)) {
            self.0.push((id.into(), line.into()));
        }
    }

    fn from_app(&mut self, line: &[u8]) {
        if self.0.is_empty() {
            return;
        }
        if let Some(answer) = serde_json::from_slice::<Value>(line).ok().filter(|a| a["type"] == "extension_ui_response") {
            self.0.retain(|(id, _)| answer["id"] != id.as_str());
        }
    }
}

/// The end of a turn that nobody heard of yet. OMP doesn't need this: our extension in there tells the app itself.
#[derive(Default)]
struct Missed(Option<Vec<u8>>);

impl Missed {
    fn heard(&mut self, line: &[u8]) {
        let is = |what: &[u8]| line.windows(what.len()).any(|w| w == what);
        if is(br#""type":"agent_end""#) {
            self.0 = Some(line.into());
        } else if is(br#""type":"agent_start""#) {
            self.0 = None;
        }
    }
}

async fn host(session: &str, program: &str, folder: &str, options: Vec<String>, setup: Option<Setup>) {
    let name = format!("{PIPE}{session}");
    // Whoever has the name first runs the session: a second host for it must not start another OMP.
    let Ok(mut pipe) = ServerOptions::new().first_pipe_instance(true).create(&name) else { return };
    let kind = setup.as_ref().and_then(|s| crate::kinds::kind(&s.kind));
    let mut command = Command::new(program);
    match &setup {
        // It tells our hook in there that this chat is ours to speak for.
        Some(setup) => command.args(setup.args(session, folder)).envs(setup.envs()).env("MOUSE_ALERTS_HOSTED", session),
        None => command.args(["--mode", "rpc-ui", "--session-id", session]).args(options),
    };
    let started = command
        .current_dir(folder)
        .env("MOUSE_ALERTS_BACKGROUND", "1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(e) => return say_goodbye(pipe, &format!("{} didn't start: {e}", kind.map_or("OMP", |k| k.name))).await,
    };
    let hello = json!({ "type": "host", "pid": child.id(), "folder": folder, "agent": kind.map(|k| k.id) }).to_string();
    let (stdin, said) = (child.stdin.take().unwrap(), lines(child.stdout.take().unwrap()));
    let (mut said, mut agent) = match setup {
        Some(setup) => {
            let (said, to) = crate::kinds::speak(setup, session, folder, stdin, said);
            (said, Agent::Acp(to))
        }
        None => (said, Agent::Omp(stdin)),
    };
    let mut errors = lines(child.stderr.take().unwrap());
    let (to_tell, mut trouble) = mpsc::unbounded_channel::<Vec<u8>>();
    let errors = tokio::spawn(async move {
        let mut tail = Vec::new();
        let mut told: Option<(String, Instant)> = None;
        while let Some(line) = errors.recv().await {
            tail.extend_from_slice(&line);
            tail.push(b'\n');
            tail.drain(..tail.len().saturating_sub(ERROR_CHARS));
            let why = kind.filter(|k| k.id == "opencode").and_then(|_| crate::acp::trouble(&String::from_utf8_lossy(&line)));
            if let Some(why) = why.filter(|w| told.as_ref().is_none_or(|(before, at)| before != w || at.elapsed() > AGAIN)) {
                let note = json!({ "type": "extension_ui_request", "method": "notify", "message": why, "notifyType": "error" });
                let _ = to_tell.send(note.to_string().into_bytes());
                told = Some((why, Instant::now()));
            }
        }
        String::from_utf8_lossy(&tail).trim().to_string()
    });

    let mut open = Open::default();
    let mut missed = Missed::default();
    'someone: loop {
        // Nobody is there.
        loop {
            tokio::select! {
                connected = pipe.connect() => if connected.is_ok() { break },
                line = said.recv() => match line {
                    Some(line) => {
                        open.from_omp(&line);
                        if kind.is_some() {
                            missed.heard(&line);
                        }
                    }
                    None => break 'someone,
                },
            }
        }
        let (from, mut to) = tokio::io::split(pipe);
        let mut asked = lines(from);
        let mut all = vec![hello.clone().into_bytes()];
        all.extend(open.0.iter().map(|(_, line)| line.clone()));
        all.extend(missed.0.take());
        let mut is_there = true;
        for line in all {
            is_there &= write(&mut to, &line).await;
        }
        while is_there {
            tokio::select! {
                line = said.recv() => match line {
                    Some(line) => {
                        open.from_omp(&line);
                        is_there = write(&mut to, &line).await;
                        if !is_there && kind.is_some() {
                            missed.heard(&line);
                        }
                    }
                    None => {
                        let why = errors.await.unwrap_or_default();
                        write(&mut to, json!({ "type": "host_exit", "error": why }).to_string().as_bytes()).await;
                        let _ = tokio::time::timeout(Duration::from_secs(2), asked.recv()).await; // until it is read
                        return;
                    }
                },
                Some(line) = trouble.recv() => is_there = write(&mut to, &line).await,
                line = asked.recv() => match line {
                    None => is_there = false,
                    Some(line) if line == END.as_bytes() => return leave(child, agent, said).await,
                    Some(line) => {
                        open.from_app(&line);
                        agent.hear(line).await;
                    }
                },
            }
        }
        drop((asked, to));
        pipe = loop {
            match ServerOptions::new().create(&name) {
                Ok(pipe) => break pipe,
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        };
    }
    let why = errors.await.unwrap_or_default();
    say_goodbye(pipe, &why).await;
}

/// OMP is gone, before anyone was there to see it.
async fn say_goodbye(mut pipe: NamedPipeServer, why: &str) {
    if tokio::time::timeout(LINGER, pipe.connect()).await.is_ok() {
        write(&mut pipe, json!({ "type": "host_exit", "error": why }).to_string().as_bytes()).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), pipe.read_u8()).await;
    }
}

/// End the session: OMP stops when its input does.
async fn leave(mut child: Child, agent: Agent, mut said: mpsc::Receiver<Vec<u8>>) {
    drop(agent);
    let gone = async {
        while said.recv().await.is_some() {} // or it waits for us to read
        let _ = child.wait().await;
    };
    if tokio::time::timeout(LEAVE, gone).await.is_err() {
        let _ = child.kill().await;
    }
}

async fn write(to: &mut (impl AsyncWriteExt + Unpin), line: &[u8]) -> bool {
    to.write_all(line).await.is_ok() && to.write_all(b"\n").await.is_ok() && to.flush().await.is_ok()
}

/// The lines of `from`, until it ends. Reading a line can't be broken off halfway, so it has its own task.
pub fn lines(from: impl AsyncReadExt + Unpin + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut from = BufReader::new(from);
        loop {
            let mut line = Vec::new();
            match from.read_until(b'\n', &mut line).await {
                Ok(1..) => {
                    line.truncate(line.trim_ascii_end().len());
                    if !line.is_empty() && tx.send(line).await.is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_only_the_questions_that_are_still_open() {
        let mut open = Open::default();
        let ids = |o: &Open| o.0.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
        for (id, method) in [("1", "select"), ("2", "notify"), ("3", "input"), ("4", "form")] {
            open.from_omp(format!(r#"{{"type":"extension_ui_request","id":"{id}","method":"{method}"}}"#).as_bytes());
        }
        assert_eq!(ids(&open), ["1", "3"]);
        open.from_app(br#"{"type":"extension_ui_response","id":"1","value":"x"}"#);
        open.from_omp(br#"{"type":"extension_ui_request","id":"5","method":"cancel","targetId":"3"}"#);
        assert!(ids(&open).is_empty());
    }

    #[test]
    fn remembers_that_a_turn_ended_until_the_next_begins() {
        let mut missed = Missed::default();
        missed.heard(br#"{"text":"\"type\":\"agent_end\"","type":"message_update"}"#); // only said
        assert!(missed.0.is_none());
        missed.heard(br#"{"aborted":false,"last":"Done.","type":"agent_end"}"#);
        missed.heard(br#"{"type":"available_commands_update"}"#);
        assert!(missed.0.is_some());
        missed.heard(br#"{"type":"agent_start"}"#);
        assert!(missed.0.is_none());
    }
}
