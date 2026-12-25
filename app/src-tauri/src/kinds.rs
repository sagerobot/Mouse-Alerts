//! The agent programs other than OMP that can run without a terminal. The host (`host.rs`) of one translates between
//! the program and the app, so that to the app it looks like an OMP: `acp.rs`, `claude.rs` and `codex.rs`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use protocol::form::Form;
use tokio::process::ChildStdin;
use tokio::sync::mpsc;

pub struct Kind {
    /// As in `Agent` of `transcript`.
    pub id: &'static str,
    pub name: &'static str,
    pub program: &'static str,
}

pub const KINDS: &[Kind] = &[
    Kind { id: "antigravity", name: "Antigravity", program: "agy" },
    Kind { id: "claude", name: "Claude Code", program: "claude" },
    Kind { id: "codex", name: "Codex", program: "codex" },
    Kind { id: "opencode", name: "OpenCode", program: "opencode" },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// The name our tools (`tools.rs`) have in the agent.
pub const TOOLS: &str = "mouse_alerts";

/// What the app tells the host of one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub kind: String,
    /// Where the chat is written down.
    pub file: PathBuf,
    /// Whether it goes on with a chat of before, and what that is called.
    pub goes_on: bool,
    pub title: String,
    /// A file with instructions to add to its own, and more of them.
    pub brief: Option<PathBuf>,
    pub rule: String,
    /// What it hears first in a new chat, unseen by the user.
    pub opener: Option<String>,
    /// Its notes, if it has any.
    pub notes: Option<PathBuf>,
}

impl Setup {
    /// How the program has to be started for chat `key`.
    pub fn args(&self, key: &str, folder: &str) -> Vec<String> {
        let fixed = match self.kind.as_str() {
            "claude" => return crate::claude::args(self, key, folder),
            "codex" => crate::codex::ARGS,
            _ => crate::acp::ARGS,
        };
        fixed.iter().map(|a| a.to_string()).collect()
    }

    /// What to have in its environment.
    pub fn envs(&self) -> Vec<(&'static str, String)> {
        // It adds the files named there to its own instructions, on top of the user's settings.
        const SETTINGS: &str = "OPENCODE_CONFIG_CONTENT";
        if self.kind != "opencode" {
            return Vec::new();
        }
        let mut settings: Value = std::env::var(SETTINGS).ok().and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        let mut files = settings["instructions"].as_array().cloned().unwrap_or_default();
        files.extend(self.brief.as_ref().map(|b| json!(b)));
        let rule = self.file.with_file_name("rule.md");
        let _ = std::fs::create_dir_all(rule.parent().unwrap_or(&rule)); // the first time
        if !self.rule.is_empty() && crate::store::replace(&rule, self.rule.as_bytes()).is_ok() {
            files.push(json!(rule));
        }
        settings["instructions"] = json!(files);
        // Only its log says why it keeps trying: see `acp::trouble`.
        vec![(SETTINGS, settings.to_string()), ("OPENCODE_PRINT_LOGS", "1".into()), ("OPENCODE_LOG_LEVEL", "ERROR".into())]
    }

    /// How an agent starts our tools for chat `key`: the program and what to give it.
    pub fn tools(&self, key: &str, folder: &str) -> Option<(PathBuf, Vec<String>)> {
        let mut args = vec![crate::tools::FLAG.to_string(), key.into(), folder.into(), self.kind.clone()];
        args.extend(self.notes.as_ref().map(|n| n.to_string_lossy().into_owned()));
        Some((std::env::current_exe().ok()?, args))
    }
}

/// Lines on their way out.
#[derive(Default)]
pub struct Out(pub Vec<Line>);

pub enum Line {
    Agent(String),
    App(String),
}

impl Out {
    pub fn agent(&mut self, frame: Value) {
        self.0.push(Line::Agent(frame.to_string()));
    }

    /// Something that happened, as OMP would tell it.
    pub fn tell(&mut self, event: Value) {
        self.0.push(Line::App(event.to_string()));
    }

    /// The answer to what the app asked with `id`.
    pub fn respond(&mut self, id: &Value, result: Result<Value, String>) {
        self.tell(match result {
            Ok(data) => json!({ "type": "response", "id": id, "success": true, "data": data }),
            Err(error) => json!({ "type": "response", "id": id, "success": false, "error": error }),
        });
    }

    /// Something to ask the user. The host keeps what starts like this until it is answered.
    pub fn dialog(&mut self, asked: Value) {
        self.0.push(Line::App(format!(r#"{{"type":"extension_ui_request",{}"#, &asked.to_string()[1..])));
    }

    /// A form of a tool server, asked by `helper` if it isn't the agent itself.
    pub fn form(&mut self, id: &str, form: &Form, helper: Option<String>) {
        let ask = form.request();
        let method = if ask.kind == protocol::RequestKind::Question { "questions" } else { "approval" };
        self.dialog(json!({ "id": id, "method": method, "tool": ask.tool, "summary": ask.summary, "detail": ask.detail, "yes": ask.yes, "url": form.url,
            "questions": ask.questions, "can_refuse": ask.can_refuse, "helper": helper }));
    }

    /// That is out of date.
    pub fn withdraw(&mut self, id: &str) {
        self.dialog(json!({ "id": format!("{id}-gone"), "method": "cancel", "targetId": id }));
    }
}

/// What the user said to a dialog.
pub fn response(frame: &Value) -> protocol::Response {
    let answers: Vec<String> = frame["answers"].as_array().into_iter().flatten().map(|a| text(a).to_string()).collect();
    let is_yes = !answers.is_empty() || matches!(text(&frame["decision"]), "allow" | "session");
    protocol::Response { decision: if is_yes { protocol::Decision::Allow } else { protocol::Decision::Deny }, answers }
}

/// What to tell the user when `name` has no login, or none that works. The pages put a button to log in under this.
pub fn not_logged_in(name: &str) -> String {
    format!("{name} isn't logged in on this PC. Log in, then send your message again.")
}

pub trait Translator: Send {
    fn begin(&mut self);
    /// The agent said this.
    fn heard(&mut self, frame: Value);
    /// The app asked this.
    fn asked(&mut self, frame: Value);
    /// What there is to send now.
    fn out(&mut self) -> Vec<Line>;
}

/// Start translating. Returns what it says to the app, and where what the app says goes; without that, it stops.
pub fn speak(
    setup: Setup, key: &str, folder: &str, mut agent: ChildStdin, mut said: mpsc::Receiver<Vec<u8>>,
) -> (mpsc::Receiver<Vec<u8>>, mpsc::UnboundedSender<Vec<u8>>) {
    let (to_app, for_app) = mpsc::channel(256);
    let (to_me, mut from_app) = mpsc::unbounded_channel::<Vec<u8>>();
    let mut translator: Box<dyn Translator> = match setup.kind.as_str() {
        "claude" => Box::new(crate::claude::Claude::new(setup, key)),
        "codex" => Box::new(crate::codex::Codex::new(setup, key, folder)),
        _ => Box::new(crate::acp::Acp::new(setup, key, folder)),
    };
    tokio::spawn(async move {
        translator.begin();
        loop {
            for line in translator.out() {
                let is_sent = match line {
                    Line::Agent(line) => agent.write_all(format!("{line}\n").as_bytes()).await.is_ok() && agent.flush().await.is_ok(),
                    Line::App(line) => to_app.send(line.into_bytes()).await.is_ok(),
                };
                if !is_sent {
                    return;
                }
            }
            tokio::select! {
                line = said.recv() => match line {
                    Some(line) => if let Ok(frame) = serde_json::from_slice(&line) { translator.heard(frame) },
                    None => return,
                },
                line = from_app.recv() => match line {
                    Some(line) => if let Ok(frame) = serde_json::from_slice(&line) { translator.asked(frame) },
                    None => return,
                },
            }
        }
    });
    (for_app, to_me)
}

pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
