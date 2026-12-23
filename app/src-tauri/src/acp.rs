//! Agent programs that speak the Agent Client Protocol (<https://agentclientprotocol.com>) instead of OMP's own. This
//! runs in the host (`host.rs`), between such a program and the app, and translates: to the app it looks like an OMP.
//!
//! Such a program keeps its chats in a form of its own, so this writes them down in OMP's form for the app to read.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::mpsc;

pub struct Kind {
    /// Also the folder its chats are in; see `Agent` in `transcript`.
    pub id: &'static str,
    pub name: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

pub const KINDS: &[Kind] = &[Kind { id: "antigravity", name: "Antigravity", program: "agy", args: &["acp"] }];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// The name our tools (`tools.rs`) have in the agent.
const TOOLS: &str = "mouse_alerts";
const OUTPUT_CHARS: usize = 20_000;
/// ACP's error for a user who isn't logged in.
const NOT_LOGGED_IN: i64 = -32000;

/// What the app tells the host of one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub kind: String,
    /// Where the chat is written down.
    pub file: PathBuf,
    /// Files with instructions to add to its own, and more of them.
    pub brief: Option<PathBuf>,
    pub rule: String,
    /// What it hears first in a new chat, unseen by the user.
    pub opener: Option<String>,
    /// Its notes, if it has any.
    pub notes: Option<PathBuf>,
}

/// Start translating. Returns what it says to the app, and where what the app says goes; without that, it stops.
pub fn speak(
    setup: Setup, key: &str, folder: &str, mut agent: ChildStdin, mut said: mpsc::Receiver<Vec<u8>>,
) -> (mpsc::Receiver<Vec<u8>>, mpsc::UnboundedSender<Vec<u8>>) {
    let (to_app, for_app) = mpsc::channel(256);
    let (to_me, mut from_app) = mpsc::unbounded_channel::<Vec<u8>>();
    let mut acp = Acp::new(setup, key, folder);
    tokio::spawn(async move {
        acp.request("initialize", json!({
            "protocolVersion": 1, "clientInfo": { "name": "mouse-alerts", "version": env!("CARGO_PKG_VERSION") },
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        }), Call::Hello);
        loop {
            acp.send_held();
            for out in std::mem::take(&mut acp.out) {
                let is_sent = match out {
                    Out::Agent(line) => agent.write_all(format!("{line}\n").as_bytes()).await.is_ok() && agent.flush().await.is_ok(),
                    Out::App(line) => to_app.send(line.into_bytes()).await.is_ok(),
                };
                if !is_sent {
                    return;
                }
            }
            tokio::select! {
                line = said.recv() => match line {
                    Some(line) => if let Ok(frame) = serde_json::from_slice(&line) { acp.heard(frame) },
                    None => return,
                },
                line = from_app.recv() => match line {
                    Some(line) => if let Ok(frame) = serde_json::from_slice(&line) { acp.asked(frame) },
                    None => return,
                },
            }
        }
    });
    (for_app, to_me)
}

enum Out {
    Agent(String),
    App(String),
}

/// What an answer of the agent is to.
enum Call {
    Hello,
    Session,
    Prompt,
    /// Something the app asked, with its id.
    App(Value),
}

/// An approval the user hasn't answered.
struct Open {
    id: String,
    /// The agent's own id of it.
    request: Value,
    step: String,
    options: Vec<Value>,
}

struct Acp {
    setup: Setup,
    name: &'static str,
    key: String,
    folder: String,
    /// What the agent calls this chat.
    own: Option<String>,
    is_ready: bool,
    failed: Option<String>,
    /// What the app asked before it was ready.
    early: Vec<Value>,
    calls: HashMap<u64, Call>,
    last: u64,
    /// Messages it hasn't finished with. Two when the user wrote while it worked: the first then ends early.
    turns: usize,
    /// Counts them.
    turn: u64,
    aborted: bool,
    /// The message it is writing, and what is in it.
    message: Option<String>,
    text: String,
    /// The last one, for the alert.
    said: String,
    /// It prints its question too, which we did already.
    is_muted: bool,
    /// Its steps, and whether each is over.
    steps: HashMap<String, bool>,
    open: Vec<Open>,
    /// What the user wrote while one was: it takes nothing until that is answered.
    held: Vec<Vec<Value>>,
    /// It was given an answer, but hasn't gone on yet.
    is_settling: bool,
    options: Value,
    commands: Vec<Value>,
    title: String,
    /// The user has said something, so what it calls the chat is about that.
    is_begun: bool,
    /// How full its memory is, in percent.
    full: f64,
    out: Vec<Out>,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// The text in the `content` of a step.
fn words(content: &Value) -> String {
    let all = content.as_array().into_iter().flatten().filter_map(|c| c["content"]["text"].as_str()).collect::<Vec<_>>().join("\n");
    match all.char_indices().nth(OUTPUT_CHARS) {
        Some((end, _)) => format!("{}\n… and more", &all[..end]),
        None => all,
    }
}

/// `new` against `old`, with `+`, `-` or a space in front of each line: one change, with a little around it.
fn changes(old: &str, new: &str) -> String {
    const AROUND: usize = 3;
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let before = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let after = old[before..].iter().rev().zip(new[before..].iter().rev()).take_while(|(a, b)| a == b).count();
    let end = old.len() - after;
    let line = |sign: char, l: &&str| format!("{sign}{l}");
    old[before.saturating_sub(AROUND)..before].iter().map(|l| line(' ', l))
        .chain(old[before..end].iter().map(|l| line('-', l)))
        .chain(new[before..new.len() - after].iter().map(|l| line('+', l)))
        .chain(old[end..].iter().take(AROUND).map(|l| line(' ', l)))
        .collect::<Vec<_>>().join("\n")
}

/// What a step is, as OMP would have it: the tool, what it was given, and a few words.
fn step_of(call: &Value) -> (String, Value, Option<String>) {
    let raw = if call["rawInput"].is_object() { &call["rawInput"] } else { &call["args"] };
    let name = text(&call["name"]);
    if name == "call_mcp_tool" {
        return (text(&raw["ToolName"]).into(), raw["Arguments"].clone(), None);
    }
    let path = call["locations"][0]["path"].as_str().or(raw["Path"].as_str());
    match (text(&call["kind"]), path) {
        ("read", Some(path)) => ("read".into(), json!({ "path": path }), None),
        ("edit", Some(path)) => ("edit".into(), json!({ "path": path }), None),
        ("execute", _) => ("bash".into(), json!({ "command": command_of(call) }), raw["toolSummary"].as_str().map(String::from)),
        _ => (if name.is_empty() { "a tool".into() } else { name.into() }, raw.clone(), call["title"].as_str().map(String::from)),
    }
}

fn command_of(call: &Value) -> &str {
    [&call["rawInput"]["CommandLine"], &call["rawInput"]["command"], &call["title"]].into_iter().find_map(Value::as_str).unwrap_or_default()
}

/// Its questions as a message, in the form the pages make buttons of.
fn questions(asked: &Value) -> String {
    let all: Vec<&Value> = asked.as_array().into_iter().flatten().collect();
    let mark = |i: usize| if all.len() == 1 { format!("{}.", i + 1) } else { "-".into() };
    all.iter().map(|q| {
        let options = q["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str().or(o["label"].as_str()));
        let options: Vec<String> = options.enumerate().map(|(i, o)| format!("{} {o}", mark(i))).collect();
        format!("{}\n\n{}", text(&q["question"]), options.join("\n")).trim().to_string()
    }).collect::<Vec<_>>().join("\n\n")
}

impl Acp {
    fn new(setup: Setup, key: &str, folder: &str) -> Self {
        let name = kind(&setup.kind).map_or("The agent", |k| k.name);
        // A chat of before says what the agent called it.
        let known = std::fs::read_to_string(&setup.file).unwrap_or_default();
        let lines = || known.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let own = lines().next().and_then(|l| l["own"].as_str().map(String::from));
        let title = lines().filter(|l| l["type"] == "title").last().map(|l| text(&l["title"]).to_string()).unwrap_or_default();
        Self {
            setup, name, key: key.into(), folder: folder.into(), is_begun: own.is_some(), own, is_ready: false, failed: None, early: Vec::new(),
            calls: HashMap::new(), last: 0, turns: 0, turn: 0, aborted: false, message: None, text: String::new(), said: String::new(),
            is_muted: false, steps: HashMap::new(), open: Vec::new(), held: Vec::new(), is_settling: false, options: Value::Null, commands: Vec::new(), title, full: 0.0, out: Vec::new(),
        }
    }

    fn request(&mut self, method: &str, params: Value, call: Call) {
        self.last += 1;
        self.calls.insert(self.last, call);
        self.out.push(Out::Agent(json!({ "jsonrpc": "2.0", "id": self.last, "method": method, "params": params }).to_string()));
    }

    fn answer(&mut self, id: &Value, result: Value) {
        self.out.push(Out::Agent(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()));
    }

    fn tell(&mut self, event: Value) {
        self.out.push(Out::App(event.to_string()));
    }

    fn respond(&mut self, id: &Value, result: Result<Value, String>) {
        self.tell(match result {
            Ok(data) => json!({ "type": "response", "id": id, "success": true, "data": data }),
            Err(error) => json!({ "type": "response", "id": id, "success": false, "error": error }),
        });
    }

    /// Write `line` down.
    fn keep(&mut self, mut line: Value) {
        line["timestamp"] = json!(crate::boxlog::utc(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())));
        let write = || {
            std::fs::create_dir_all(self.setup.file.parent().unwrap_or(Path::new(".")))?;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&self.setup.file)?;
            file.write_all(format!("{line}\n").as_bytes())
        };
        if let Err(e) = write() {
            self.tell(json!({ "type": "notice", "level": "error", "message": format!("This chat can't be saved: {e}") }));
        }
    }

    // ---- what the agent says ----

    fn heard(&mut self, frame: Value) {
        match (frame["method"].as_str(), &frame["id"]) {
            (Some("session/update"), _) => self.update(&frame["params"]["update"]),
            (Some("session/request_permission"), id) => self.permission(id, &frame["params"]),
            (Some(_), Value::Null) => {}
            (Some(method), id) => self.out.push(Out::Agent(json!({
                "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("{method} isn't supported") },
            }).to_string())),
            (None, id) => {
                let Some(call) = id.as_u64().and_then(|id| self.calls.remove(&id)) else { return };
                let result = if frame["error"].is_null() { Ok(&frame["result"]) } else { Err(&frame["error"]) };
                self.answered(call, result);
            }
        }
    }

    fn why(&self, error: &Value) -> String {
        if error["code"] == NOT_LOGGED_IN {
            let program = kind(&self.setup.kind).map_or("it", |k| k.program);
            return format!("{} isn't logged in on this PC. Open a terminal, type {program}, and log in there once.", self.name);
        }
        [&error["data"]["message"], &error["data"]["details"], &error["message"]].into_iter().find_map(Value::as_str)
            .unwrap_or("Something went wrong.").to_string()
    }

    fn answered(&mut self, call: Call, result: Result<&Value, &Value>) {
        match (call, result) {
            (Call::Hello, Ok(_)) => self.open_session(),
            (Call::Session, Ok(session)) => {
                self.options = session["configOptions"].clone();
                if self.own.is_none() {
                    self.own = Some(text(&session["sessionId"]).into());
                    self.keep(json!({ "type": "session", "id": self.key, "cwd": self.folder, "own": self.own }));
                }
                self.is_ready = true;
                if let Some(opener) = self.setup.opener.take() {
                    self.prompt(&opener, Vec::new(), false);
                }
                for asked in std::mem::take(&mut self.early) {
                    self.asked(asked);
                }
            }
            (Call::Hello | Call::Session, Err(error)) => {
                self.failed = Some(self.why(error));
                for asked in std::mem::take(&mut self.early) {
                    self.asked(asked);
                }
            }
            (Call::Prompt, result) => {
                self.is_settling = false;
                self.flush();
                match result {
                    Ok(done) => self.aborted = done["stopReason"] == "cancelled",
                    Err(error) => {
                        let text = format!("{} stopped with an error: {}", self.name, self.why(error));
                        self.write_message(text);
                    }
                }
                self.turns = self.turns.saturating_sub(1);
                if self.turns == 0 {
                    self.close_all();
                    self.tell(json!({ "type": "agent_end", "isTerminal": true, "last": self.said, "aborted": self.aborted }));
                }
            }
            (Call::App(id), Ok(result)) => {
                if result["configOptions"].is_array() {
                    self.options = result["configOptions"].clone();
                }
                self.respond(&id, Ok(json!({})));
            }
            (Call::App(id), Err(error)) => {
                let why = self.why(error);
                self.respond(&id, Err(why));
            }
        }
    }

    fn open_session(&mut self) {
        let brief = self.setup.brief.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let more = [brief.as_deref().unwrap_or_default(), &self.setup.rule].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        let tools: Vec<Value> = std::env::current_exe().ok().map(|exe| {
            let mut args = vec![crate::tools::FLAG.to_string(), self.key.clone(), self.folder.clone(), self.setup.kind.clone()];
            args.extend(self.setup.notes.as_ref().map(|n| n.to_string_lossy().into_owned()));
            json!({ "name": TOOLS, "command": exe, "args": args, "env": [] })
        }).into_iter().collect();
        let mut params = json!({ "cwd": self.folder, "mcpServers": tools });
        if !more.is_empty() {
            params["_meta"] = json!({ "antigravity": { "systemPrompt": { "append": more } } });
        }
        match &self.own {
            Some(own) => {
                params["sessionId"] = json!(own);
                self.request("session/resume", params, Call::Session);
            }
            None => self.request("session/new", params, Call::Session),
        }
    }

    fn update(&mut self, update: &Value) {
        match text(&update["sessionUpdate"]) {
            "agent_message_chunk" if !self.is_muted => {
                self.write(&update["messageId"]);
                let more = text(&update["content"]["text"]);
                self.text.push_str(more);
                self.tell(json!({ "type": "message_update", "assistantMessageEvent": { "type": "text_delta", "delta": more } }));
            }
            "agent_thought_chunk" => {
                self.write(&update["messageId"]);
                self.tell(json!({ "type": "message_update", "assistantMessageEvent": { "type": "thinking_delta", "delta": update["content"]["text"] } }));
            }
            "tool_call" | "tool_call_update" => self.step(update),
            "plan" => {
                self.keep(json!({ "type": "custom", "customType": "user_todo_edit", "data": { "phases": [{ "tasks": update["entries"] }] } }));
            }
            "session_info_update" if self.is_begun => {
                if let Some(title) = update["title"].as_str().filter(|t| !t.is_empty() && *t != self.title) {
                    self.call_it(title);
                    self.tell(json!({ "type": "session_info_update" }));
                }
            }
            "usage_update" => {
                if let (Some(used), Some(size @ 1..)) = (update["used"].as_f64(), update["size"].as_u64()) {
                    self.full = used * 100.0 / size as f64;
                }
            }
            "available_commands_update" => {
                self.commands = update["availableCommands"].as_array().cloned().unwrap_or_default();
                self.tell(json!({ "type": "available_commands_update", "commands": self.commands }));
            }
            "config_option_update" => {
                self.options = update["configOptions"].clone();
                self.tell(json!({ "type": "config_update" }));
            }
            _ => {}
        }
    }

    fn call_it(&mut self, title: &str) {
        self.title = title.into();
        self.keep(json!({ "type": "title", "title": title }));
    }

    /// It goes on with message `id`, or begins it.
    fn write(&mut self, id: &Value) {
        let id = text(id);
        if self.message.as_deref() != Some(id) {
            self.flush();
            self.message = Some(id.into());
            self.tell(json!({ "type": "message_start", "message": { "role": "assistant" } }));
        }
    }

    /// The message it was writing is done.
    fn flush(&mut self) {
        if self.message.take().is_none() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() {
            self.keep_said(json!([{ "type": "text", "text": text }]));
            self.said = text;
        }
        self.tell(json!({ "type": "message_end", "message": { "role": "assistant" } }));
    }

    /// A message that doesn't come in pieces.
    fn write_message(&mut self, text: String) {
        self.flush();
        self.keep_said(json!([{ "type": "text", "text": text }]));
        self.said = text;
        for kind in ["message_start", "message_end"] {
            self.tell(json!({ "type": kind, "message": { "role": "assistant" } }));
        }
    }

    /// All of a turn has one id, so that its steps stay open until they are over.
    fn keep_said(&mut self, content: Value) {
        self.keep(json!({ "type": "message", "message": { "role": "assistant", "id": format!("turn-{}", self.turn), "content": content } }));
    }

    fn step(&mut self, call: &Value) {
        let id = text(&call["toolCallId"]).to_string();
        let status = text(&call["status"]);
        let is_over = status == "completed" || status == "failed";
        if status != "pending" {
            self.is_settling = false;
            self.drop_open(|o| o.step == id); // answered some other way
        }
        if !self.steps.contains_key(&id) {
            if call["name"] == "ask_question" {
                self.steps.insert(id, true);
                self.is_muted = true;
                let asked = if call["rawInput"].is_object() { &call["rawInput"] } else { &call["args"] };
                let asked = questions(&asked["questions"]);
                return self.write_message(asked);
            }
            self.flush();
            self.steps.insert(id.clone(), false);
            let (name, args, intent) = step_of(call);
            self.keep_said(json!([{ "type": "toolCall", "id": id, "name": name, "arguments": args, "intent": intent }]));
            self.tell(json!({ "type": "tool_execution_start" }));
        }
        if self.steps[&id] {
            return;
        }
        let output = words(&call["content"]);
        if is_over {
            let diff: Vec<String> = call["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "diff")
                .map(|c| changes(text(&c["oldText"]), text(&c["newText"]))).collect();
            self.close(&id, status == "failed", output, diff.join("\n"));
            self.tell(json!({ "type": "tool_execution_end" }));
        } else if !output.is_empty() {
            self.tell(json!({ "type": "tool_execution_update", "partialResult": { "content": [{ "type": "text", "text": output }] } }));
        }
    }

    fn close(&mut self, id: &str, failed: bool, output: String, diff: String) {
        self.steps.insert(id.into(), true);
        self.keep(json!({ "type": "message", "message": {
            "role": "toolResult", "toolCallId": id, "isError": failed, "content": [{ "type": "text", "text": output }], "details": { "diff": diff },
        } }));
    }

    /// The turn is over, so nothing is at work: what goes on in the background is the agent's to look after.
    fn close_all(&mut self) {
        let left: Vec<String> = self.steps.iter().filter(|(_, over)| !**over).map(|(id, _)| id.clone()).collect();
        for id in left {
            self.close(&id, false, String::new(), String::new());
        }
        self.steps.clear();
        self.drop_open(|_| true);
    }

    // ---- approvals ----

    fn permission(&mut self, request: &Value, params: &Value) {
        let call = &params["toolCall"];
        let options = params["options"].as_array().cloned().unwrap_or_default();
        let raw = &call["rawInput"];
        // Our own tools only do what the user sees, and ask themselves where that is needed.
        if raw["ServerName"] == TOOLS && call["name"] == "call_mcp_tool" {
            return self.choose(request, &options, &["allow_once", "allow_always"]);
        }
        let (name, args, _) = step_of(call);
        let (tool, wants, detail) = match (text(&call["kind"]), name.as_str()) {
            ("execute", "bash") => ("PowerShell", "run a command".to_string(), command_of(call).to_string()),
            ("edit", _) => ("Edit", "change a file".into(), text(&args["path"]).to_string()),
            _ => (name.as_str(), format!("use {}", name.replace('_', " ")), if args.is_object() { format!("{args:#}") } else { text(&call["title"]).into() }),
        };
        self.last += 1;
        let id = format!("approval-{}", self.last);
        let always = options.iter().find(|o| o["kind"] == "allow_always").map(|o| text(&o["name"]).to_string());
        let asked = json!({
            "id": id, "method": "approval", "tool": tool, "summary": format!("{} wants to {wants}", self.name), "detail": detail, "session": always,
        });
        self.open.push(Open { id, request: request.clone(), step: text(&call["toolCallId"]).into(), options });
        self.dialog(asked);
    }

    /// The host keeps what starts like this until it is answered.
    fn dialog(&mut self, asked: Value) {
        self.out.push(Out::App(format!(r#"{{"type":"extension_ui_request",{}"#, &asked.to_string()[1..])));
    }

    /// Answer with the first of `kinds` it offers.
    fn choose(&mut self, request: &Value, options: &[Value], kinds: &[&str]) {
        let choice = kinds.iter().find_map(|k| options.iter().find(|o| o["kind"] == *k)).map(|o| o["optionId"].clone());
        let outcome = choice.map_or(json!({ "outcome": "cancelled" }), |id| json!({ "outcome": "selected", "optionId": id }));
        self.answer(request, json!({ "outcome": outcome }));
    }

    /// These are out of date: take them off the screen, and let go of the agent.
    fn drop_open(&mut self, which: impl Fn(&Open) -> bool) {
        let (gone, open) = std::mem::take(&mut self.open).into_iter().partition(|o| which(o));
        self.open = open;
        for Open { id, request, .. } in gone {
            self.answer(&request, json!({ "outcome": { "outcome": "cancelled" } }));
            self.dialog(json!({ "id": format!("{id}-gone"), "method": "cancel", "targetId": id }));
        }
    }

    // ---- what the app asks ----

    /// What there is to choose from: `model` or `thought_level`.
    fn option(&self, category: &str) -> Option<&Value> {
        self.options.as_array()?.iter().find(|o| o["category"] == category)
    }

    fn state(&self) -> Value {
        let (model, level) = (self.option("model"), self.option("thought_level"));
        let id = model.map_or("", |m| text(&m["currentValue"]));
        let choices = |o: Option<&Value>| o.and_then(|o| o["options"].as_array().cloned()).unwrap_or_default();
        let name = choices(model).iter().find(|m| m["value"] == id).map(|m| text(&m["name"]).to_string());
        json!({
            "sessionId": self.key, "sessionName": self.title, "isStreaming": self.turns > 0, "contextUsage": { "percent": self.full },
            "model": { "provider": self.name, "id": id, "name": name },
            "configuredThinkingLevel": level.map(|l| l["currentValue"].clone()),
            "thinkingLevels": choices(level).iter().map(|l| l["value"].clone()).collect::<Vec<_>>(),
        })
    }

    fn asked(&mut self, frame: Value) {
        let id = &frame["id"];
        if let Some(why) = &self.failed {
            let why = why.clone();
            return self.respond(id, Err(why));
        }
        if !self.is_ready {
            return self.early.push(frame);
        }
        match text(&frame["type"]) {
            "get_state" => self.respond(id, Ok(self.state())),
            "get_available_commands" => self.respond(id, Ok(json!({ "commands": self.commands }))),
            "prompt" => {
                self.prompt(text(&frame["message"]), frame["images"].as_array().cloned().unwrap_or_default(), true);
                self.respond(id, Ok(json!({})));
            }
            "set_session_name" => {
                self.call_it(text(&frame["name"]));
                self.respond(id, Ok(json!({})));
            }
            "abort_and_restore_queue" => {
                self.held.clear();
                self.drop_open(|_| true);
                self.out.push(Out::Agent(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": self.own } }).to_string()));
                self.respond(id, Ok(json!({})));
            }
            "get_model_picker" => {
                let model = self.option("model").cloned().unwrap_or_default();
                let rows: Vec<Value> = model["options"].as_array().into_iter().flatten().map(|m| json!({
                    "provider": self.name, "id": m["value"], "name": m["name"], "current": m["value"] == model["currentValue"],
                })).collect();
                self.respond(id, Ok(json!({ "rows": rows })));
            }
            "set_model" => self.set("model", &frame["modelId"], id),
            "set_thinking_level" => self.set("thought_level", &frame["level"], id),
            "extension_ui_response" => {
                let Some(at) = self.open.iter().position(|o| *id == o.id.as_str()) else { return };
                let Open { request, options, .. } = self.open.remove(at);
                let kinds: &[&str] = match text(&frame["decision"]) {
                    "session" => &["allow_always", "allow_once"],
                    "allow" => &["allow_once"],
                    _ => &["reject_once", "reject_always"],
                };
                self.choose(&request, &options, kinds);
                self.is_settling = self.turns > 0;
            }
            "set_event_filter" => {}
            other => {
                let why = format!("{} can't do that ({other}).", self.name);
                self.respond(id, Err(why));
            }
        }
    }

    fn set(&mut self, category: &str, value: &Value, id: &Value) {
        let Some(option) = self.option(category).map(|o| o["id"].clone()) else {
            let why = format!("{} has nothing to choose there.", self.name);
            return self.respond(id, Err(why));
        };
        self.request("session/set_config_option", json!({ "sessionId": self.own, "configId": option, "value": value }), Call::App(id.clone()));
    }

    fn prompt(&mut self, message: &str, images: Vec<Value>, is_users: bool) {
        self.flush();
        self.turn += 1;
        let text = (!message.is_empty()).then(|| json!({ "type": "text", "text": message }));
        let content: Vec<Value> = text.into_iter().chain(images).collect();
        if is_users {
            self.is_begun = true;
            self.keep(json!({ "type": "message", "message": { "role": "user", "content": content } }));
        }
        self.held.push(content);
        self.send_held();
    }

    fn send_held(&mut self) {
        if !self.open.is_empty() || self.is_settling {
            return;
        }
        for content in std::mem::take(&mut self.held) {
            self.send(content);
        }
    }

    fn send(&mut self, content: Vec<Value>) {
        self.is_muted = false;
        self.turns += 1;
        if self.turns == 1 {
            self.said.clear();
            self.aborted = false;
            self.tell(json!({ "type": "agent_start" }));
        }
        self.request("session/prompt", json!({ "sessionId": self.own, "prompt": content }), Call::Prompt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Test {
        acp: Acp,
        dir: PathBuf,
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Test {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("acp-{}", uuid::Uuid::new_v4()));
            let setup = Setup { kind: "antigravity".into(), file: dir.join("antigravity").join("key-1.jsonl"), ..Default::default() };
            Self { acp: Acp::new(setup, "key-1", "C:\\Game"), dir }
        }

        /// One that has started.
        fn ready() -> Self {
            let mut t = Self::new();
            t.acp.request("initialize", json!({}), Call::Hello);
            t.agent(json!({ "id": 1, "result": {} }));
            t.agent(json!({ "id": 2, "result": { "sessionId": "own-1", "configOptions": [
                { "id": "m", "category": "model", "currentValue": "neon", "options": [{ "value": "neon", "name": "Gemini Neon" }, { "value": "opus", "name": "Opus" }] },
                { "id": "t", "category": "thought_level", "currentValue": "high", "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }] },
            ] } }));
            t.sent();
            t
        }

        fn agent(&mut self, frame: Value) {
            self.acp.heard(frame);
        }

        fn update(&mut self, update: Value) {
            self.agent(json!({ "method": "session/update", "params": { "update": update } }));
        }

        fn app(&mut self, frame: Value) {
            self.acp.asked(frame);
        }

        /// What went to the agent, and to the app, since last time.
        fn sent(&mut self) -> (Vec<Value>, Vec<Value>) {
            let (mut agent, mut app) = (Vec::new(), Vec::new());
            for out in std::mem::take(&mut self.acp.out) {
                match out {
                    Out::Agent(l) => agent.push(serde_json::from_str(&l).unwrap()),
                    Out::App(l) => app.push(serde_json::from_str(&l).unwrap()),
                }
            }
            (agent, app)
        }

        /// The chat as the app reads it.
        fn chat(&self) -> Vec<String> {
            let homes = server::transcript::Homes { omp: self.dir.join("-"), claude: self.dir.join("-"), own: self.dir.clone() };
            let (agent, file) = homes.find("key-1").unwrap();
            let mut t = server::transcript::Transcript::new(agent, file);
            t.update().unwrap();
            t.live().iter().map(|i| format!("{:?}{} {}", i.who, if i.failed { "!" } else { "" }, i.text)).collect()
        }
    }

    fn kinds(events: &[Value]) -> Vec<&str> {
        events.iter().map(|e| text(&e["type"])).collect()
    }

    #[test]
    fn a_turn_is_told_as_omp_would_and_written_down() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "c1", "message": "Fix the shop" }));
        let (agent, app) = t.sent();
        assert_eq!((text(&agent[0]["method"]), text(&agent[0]["params"]["sessionId"]), text(&agent[0]["params"]["prompt"][0]["text"])), ("session/prompt", "own-1", "Fix the shop"));
        assert_eq!(kinds(&app), ["agent_start", "response"]);
        t.update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "s1", "content": { "type": "text", "text": "Let me " } }));
        t.update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "s1", "content": { "type": "text", "text": "look." } }));
        let run = |status: &str| json!({ "toolCallId": "r", "name": "run_command", "status": status, "kind": "execute", "title": "npm test", "rawInput": { "CommandLine": "npm test" } });
        for (update, status) in [("tool_call", "in_progress"), ("tool_call_update", "completed"), ("tool_call_update", "completed")] {
            let mut call = run(status);
            call["sessionUpdate"] = json!(update);
            t.update(call);
        }
        t.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "e", "status": "failed", "kind": "edit", "locations": [{ "path": "C:\\Game\\shop.json" }] }));
        t.update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "s2", "content": { "type": "text", "text": "Done." } }));
        t.agent(json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        let (_, app) = t.sent();
        let end = app.last().unwrap();
        assert_eq!((text(&end["type"]), text(&end["last"]), &end["aborted"]), ("agent_end", "Done.", &json!(false)));
        assert_eq!(t.chat(), ["User Fix the shop", "Agent Let me look.", "Step Running npm test", "Step! Editing shop.json", "Agent Done."]);
        t.app(json!({ "type": "get_state", "id": "c2" }));
        let state = &t.sent().1[0]["data"];
        assert_eq!((text(&state["sessionId"]), text(&state["model"]["name"]), state["thinkingLevels"].as_array().unwrap().len(), &state["isStreaming"]), ("key-1", "Gemini Neon", 2, &json!(false)));
    }

    #[test]
    fn writing_while_it_works_is_not_the_end_of_the_turn() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "1", "message": "One" }));
        t.app(json!({ "type": "prompt", "id": "2", "message": "Two" }));
        t.sent();
        t.agent(json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        assert!(t.sent().1.is_empty());
        t.agent(json!({ "id": 4, "result": { "stopReason": "cancelled" } }));
        let (_, app) = t.sent();
        assert_eq!((kinds(&app), &app[0]["aborted"]), (vec!["agent_end"], &json!(true)));
    }

    #[test]
    fn what_the_user_writes_waits_for_their_own_answer() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "1", "message": "One" }));
        let ask = json!({ "method": "session/request_permission", "id": "7", "params": { "toolCall": { "toolCallId": "r", "kind": "execute", "title": "dir" }, "options": [{ "optionId": "y", "kind": "allow_once" }] } });
        t.agent(ask.clone());
        t.app(json!({ "type": "prompt", "id": "2", "message": "Two" }));
        let (agent, app) = t.sent();
        assert_eq!(agent.len(), 1); // only the first
        let dialog = app.iter().find(|a| a["method"] == "approval").unwrap()["id"].clone();
        t.app(json!({ "type": "extension_ui_response", "id": dialog, "decision": "allow" }));
        t.acp.send_held();
        let (agent, _) = t.sent();
        assert_eq!((agent.len(), text(&agent[0]["result"]["outcome"]["optionId"])), (1, "y")); // it has to take that in first
        t.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "r", "kind": "execute", "title": "dir", "status": "in_progress" }));
        t.acp.send_held();
        let (agent, _) = t.sent();
        assert_eq!((text(&agent[0]["params"]["prompt"][0]["text"]), t.acp.turns), ("Two", 2));
        // Not after the user stopped it.
        t.agent(ask);
        t.app(json!({ "type": "prompt", "id": "3", "message": "Three" }));
        t.app(json!({ "type": "abort_and_restore_queue", "id": "4" }));
        t.acp.send_held();
        assert!(t.sent().0.iter().all(|a| a["method"] != "session/prompt"));
    }

    #[test]
    fn the_user_decides_and_only_our_own_tools_go_ahead() {
        let mut t = Test::ready();
        let ask = |id: &str, call: Value| json!({ "method": "session/request_permission", "id": id, "params": { "toolCall": call,
            "options": [{ "optionId": "y", "kind": "allow_once" }, { "optionId": "n", "kind": "reject_once" }] } });
        let run = json!({ "toolCallId": "r", "name": "run_command", "kind": "execute", "rawInput": { "CommandLine": "rm -r x" } });
        t.agent(ask("7", run.clone()));
        let line = match &t.acp.out[0] { Out::App(l) => l.clone(), _ => panic!() };
        assert!(line.starts_with(r#"{"type":"extension_ui_request""#)); // or the host wouldn't keep it
        let (agent, app) = t.sent();
        assert_eq!((agent.len(), text(&app[0]["tool"]), text(&app[0]["detail"])), (0, "PowerShell", "rm -r x"));
        t.app(json!({ "type": "extension_ui_response", "id": app[0]["id"], "decision": "deny" }));
        t.app(json!({ "type": "extension_ui_response", "id": app[0]["id"], "decision": "allow" })); // too late
        let (agent, _) = t.sent();
        assert_eq!((agent.len(), &agent[0]["id"], text(&agent[0]["result"]["outcome"]["optionId"])), (1, &json!("7"), "n"));

        let mcp = |server: &str, name: &str| json!({ "toolCallId": "m", "name": name, "kind": "execute", "rawInput": { "ServerName": server, "ToolName": "group_chat" } });
        t.agent(ask("8", mcp("mouse_alerts", "call_mcp_tool")));
        assert_eq!(text(&t.sent().0[0]["result"]["outcome"]["optionId"]), "y");
        for call in [mcp("other", "call_mcp_tool"), mcp("mouse_alerts", "run_command")] {
            t.agent(ask("9", call));
            assert!(t.sent().0.is_empty());
        }

        // Stopping it leaves nothing to answer.
        t.app(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        let (agent, app) = t.sent();
        assert_eq!((agent.len(), app.iter().filter(|a| a["method"] == "cancel").count()), (3, 2));
        assert_eq!(text(&agent[0]["result"]["outcome"]["outcome"]), "cancelled");
    }

    #[test]
    fn its_questions_become_a_message_with_choices() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "1", "message": "Ask me" }));
        let asked = json!({ "questions": [{ "question": "Which fruit?", "options": ["apple", "pear"] }] });
        t.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "q", "name": "ask_question", "status": "pending", "args": asked }));
        t.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Which fruit?\n- [1] apple" } }));
        t.agent(json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        assert_eq!(text(&t.sent().1.last().unwrap()["last"]), "Which fruit?\n\n1. apple\n2. pear");
        assert_eq!(t.chat(), ["User Ask me", "Agent Which fruit?\n\n1. apple\n2. pear"]);
        t.app(json!({ "type": "prompt", "id": "2", "message": "pear" }));
        t.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Good." } }));
        t.agent(json!({ "id": 4, "result": {} }));
        assert_eq!(t.chat().last().unwrap(), "Agent Good.");
    }

    #[test]
    fn goes_on_with_a_chat_of_before() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "1", "message": "Hi" }));
        t.update(json!({ "sessionUpdate": "session_info_update", "title": "Greeting" }));
        t.acp = Acp::new(t.acp.setup.clone(), "key-1", "C:\\Game");
        t.app(json!({ "type": "get_state", "id": "early" }));
        t.acp.request("initialize", json!({}), Call::Hello);
        t.agent(json!({ "id": 1, "result": {} }));
        let (agent, app) = t.sent();
        assert_eq!((text(&agent[1]["method"]), text(&agent[1]["params"]["sessionId"]), app.len()), ("session/resume", "own-1", 0));
        t.agent(json!({ "id": 2, "result": {} }));
        let (_, app) = t.sent();
        assert_eq!((text(&app[0]["id"]), text(&app[0]["data"]["sessionName"])), ("early", "Greeting"));
        assert_eq!(t.chat(), ["User Hi"]);
    }

    #[test]
    fn says_why_it_does_not_start() {
        let mut t = Test::new();
        t.acp.request("initialize", json!({}), Call::Hello);
        t.app(json!({ "type": "get_state", "id": "a" }));
        t.agent(json!({ "id": 1, "result": {} }));
        t.agent(json!({ "id": 2, "error": { "code": -32000, "message": "Authentication required" } }));
        let (_, app) = t.sent();
        assert!(app[0]["success"] == false && text(&app[0]["error"]).starts_with("Antigravity isn't logged in"));
        assert!(!t.acp.setup.file.exists());
    }

    #[test]
    fn shows_only_the_lines_that_changed() {
        assert_eq!(changes("a\nb\nc\nd\ne\nf", "a\nb\nc\nd\nX\nf"), " b\n c\n d\n-e\n+X\n f");
        assert_eq!(changes("", "one\ntwo"), "+one\n+two");
        assert_eq!(changes("a\na", "a\na\na"), " a\n a\n+a");
    }
}
