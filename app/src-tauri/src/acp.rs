//! Agent programs that speak the Agent Client Protocol (<https://agentclientprotocol.com>) instead of OMP's own. This
//! runs in the host (`host.rs`), between such a program and the app, and translates: to the app it looks like an OMP.
//!
//! Such a program keeps its chats in a form of its own, so this writes them down in OMP's form for the app to read.

use std::collections::HashMap;

use protocol::change::diff;
use protocol::form::Form;
use serde_json::{json, Value};

use crate::book::Book;
use crate::kinds::{kind, not_logged_in, response, text, Line, Out, Setup, Translator, TOOLS};

pub const ARGS: &[&str] = &["acp"];
const OUTPUT_CHARS: usize = 20_000;
/// ACP's error for a user who isn't logged in.
const NOT_LOGGED_IN: i64 = -32000;

/// What an answer of the agent is to.
enum Call {
    Hello,
    Session,
    Prompt,
    /// Something the app asked, with its id.
    App(Value),
}

/// An approval or question the user hasn't answered.
struct Open {
    id: String,
    /// The agent's own id of it.
    request: Value,
    step: String,
    options: Vec<Value>,
    /// Something to fill in, rather than an approval.
    form: Option<Form>,
}

pub struct Acp {
    setup: Setup,
    name: &'static str,
    key: String,
    folder: String,
    book: Book,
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
    aborted: bool,
    /// The message it is writing, and what is in it.
    message: Option<String>,
    text: String,
    /// The last one, for the alert.
    said: String,
    /// OpenCode works a little differently.
    is_opencode: bool,
    /// What it called its steps at first: later that is what they do.
    names: HashMap<String, String>,
    /// Its steps, and whether each is over.
    steps: HashMap<String, bool>,
    open: Vec<Open>,
    /// What it can't take yet, and whether the user wrote that: while something is open, or for OpenCode, while it works.
    held: Vec<(Vec<Value>, bool)>,
    /// It was given an answer, but hasn't gone on yet.
    is_settling: bool,
    options: Value,
    commands: Vec<Value>,
    title: String,
    /// The user has said something, so what it calls the chat is about that.
    is_begun: bool,
    /// How full its memory is, in percent.
    full: f64,
    out: Out,
}

/// The text in the `content` of a step.
fn words(content: &Value) -> String {
    let all = content.as_array().into_iter().flatten().filter_map(|c| c["content"]["text"].as_str()).collect::<Vec<_>>().join("\n");
    match all.char_indices().nth(OUTPUT_CHARS) {
        Some((end, _)) => format!("{}\n… and more", &all[..end]),
        None => all,
    }
}

/// What a step did or would do to files.
fn changes(call: &Value) -> String {
    let all: Vec<&Value> = call["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "diff").collect();
    let is_one = all.iter().all(|c| c["path"] == all[0]["path"]);
    let one = |c: &&Value| {
        let lines = diff(text(&c["oldText"]), text(&c["newText"]));
        if is_one { lines } else { format!("{}\n{lines}", text(&c["path"])) }
    };
    all.iter().map(one).collect::<Vec<_>>().join(if is_one { "\n" } else { "\n\n" })
}

pub const TOO_OLD: &str = "This OpenCode is too old to run here. Open a terminal and type: opencode upgrade";

/// Why OpenCode can't reach its model, from a line of its log: it tries again and again without a word.
pub fn trouble(line: &str) -> Option<String> {
    if !line.contains("message=\"stream error\"") || line.contains("small=true") {
        return None; // small: it was only thinking of a title
    }
    let (_, why) = line.split_once("error.error=\"")?;
    let why = why.split('"').next()?;
    let why = match why.split_once(": ") {
        Some((name, why)) if name.starts_with("AI_") => why,
        _ => why,
    };
    let why = why.split(". ").next()?.trim_end_matches('.');
    Some(format!("OpenCode keeps trying, but its model doesn't answer: {why}."))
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

/// The helper of OpenCode that a step is of.
fn helper_of(call: &Value) -> Option<&str> {
    call["_meta"]["opencode/child-session"].as_object().map(|child| child.get("title").and_then(Value::as_str).unwrap_or("Helper"))
}

fn command_of(call: &Value) -> &str {
    [&call["rawInput"]["CommandLine"], &call["rawInput"]["command"], &call["title"]].into_iter().find_map(Value::as_str).unwrap_or_default()
}

impl Acp {
    pub fn new(setup: Setup, key: &str, folder: &str) -> Self {
        let name = kind(&setup.kind).map_or("The agent", |k| k.name);
        let (book, before) = Book::open(&setup.file);
        let is_opencode = setup.kind == "opencode";
        Self {
            setup, name, key: key.into(), folder: folder.into(), book, is_begun: before.own.is_some(), own: before.own, is_ready: false, failed: None, early: Vec::new(),
            calls: HashMap::new(), last: 0, turns: 0, aborted: false, message: None, text: String::new(), said: String::new(),
            is_opencode, names: HashMap::new(), steps: HashMap::new(), open: Vec::new(), held: Vec::new(), is_settling: false, options: Value::Null, commands: Vec::new(), title: before.title, full: 0.0, out: Out::default(),
        }
    }

    fn request(&mut self, method: &str, params: Value, call: Call) {
        self.last += 1;
        self.calls.insert(self.last, call);
        self.out.0.push(Line::Agent(json!({ "jsonrpc": "2.0", "id": self.last, "method": method, "params": params }).to_string()));
    }

    fn answer(&mut self, id: &Value, result: Value) {
        self.out.0.push(Line::Agent(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()));
    }

    fn tell(&mut self, event: Value) {
        self.out.tell(event);
    }

    fn respond(&mut self, id: &Value, result: Result<Value, String>) {
        self.out.respond(id, result);
    }

    // ---- what the agent says ----

    fn why(&self, error: &Value) -> String {
        if error["code"] == NOT_LOGGED_IN {
            return not_logged_in(self.name);
        }
        [&error["data"]["message"], &error["data"]["details"], &error["message"]].into_iter().find_map(Value::as_str)
            .unwrap_or("Something went wrong.").to_string()
    }

    fn answered(&mut self, call: Call, result: Result<&Value, &Value>) {
        match (call, result) {
            // One from before it could go on with a chat gets stuck in other ways too.
            (Call::Hello, Ok(it)) if self.is_opencode && it["agentCapabilities"]["sessionCapabilities"]["resume"].is_null() => {
                self.failed = Some(TOO_OLD.into());
                for asked in std::mem::take(&mut self.early) {
                    self.asked(asked);
                }
            }
            (Call::Hello, Ok(_)) => self.open_session(),
            (Call::Session, Ok(session)) => {
                self.options = session["configOptions"].clone();
                if self.own.is_none() {
                    let own = text(&session["sessionId"]);
                    self.own = Some(own.into());
                    self.book.begin(&mut self.out, &self.key, &self.folder, own);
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
        let tools: Vec<Value> = self.setup.tools(&self.key, &self.folder)
            .map(|(exe, args)| json!({ "name": TOOLS, "command": exe, "args": args, "env": [] })).into_iter().collect();
        let mut params = json!({ "cwd": self.folder, "mcpServers": tools });
        if !more.is_empty() && !self.is_opencode { // that reads them itself: see `Setup::envs`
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
            "agent_message_chunk" => {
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
                self.book.todos(&mut self.out, update["entries"].clone());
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
        self.book.title(&mut self.out, title);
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
            self.book.words(&mut self.out, &text);
            self.said = text;
        }
        self.tell(json!({ "type": "message_end", "message": { "role": "assistant" } }));
    }

    /// A message that doesn't come in pieces.
    fn write_message(&mut self, text: String) {
        self.flush();
        self.book.words(&mut self.out, &text);
        self.said = text;
        for kind in ["message_start", "message_end"] {
            self.tell(json!({ "type": kind, "message": { "role": "assistant" } }));
        }
    }

    /// `call` as Antigravity would tell it.
    fn named(&self, call: &Value) -> Value {
        let mut call = call.clone();
        if let Some(name) = self.names.get(text(&call["toolCallId"])) {
            if call["title"] == name.as_str() {
                call["title"] = Value::Null; // that says no more than its name
            }
            call["name"] = json!(name.strip_prefix(TOOLS).map_or(name.as_str(), |n| n.trim_start_matches('_')));
        }
        call
    }

    fn step(&mut self, call: &Value) {
        let id = text(&call["toolCallId"]).to_string();
        if self.is_opencode && call["status"] == "pending" {
            // It doesn't say yet what it is about to do, only with what.
            self.names.insert(id, text(&call["title"]).into());
            return;
        }
        let call = &self.named(call);
        let status = text(&call["status"]);
        let is_over = status == "completed" || status == "failed";
        // OpenCode says "in_progress" while it waits for the user too.
        if is_over || (status != "pending" && !self.is_opencode) {
            self.is_settling = false;
            self.drop_open(|o| o.step == id && (is_over || o.form.is_none())); // answered some other way
        }
        if !self.steps.contains_key(&id) {
            self.flush();
            self.steps.insert(id.clone(), false);
            let (name, args, intent) = step_of(call);
            self.book.step(&mut self.out, &id, &name, &args, intent);
            self.tell(json!({ "type": "tool_execution_start" }));
        }
        if self.steps[&id] {
            return;
        }
        let output = words(&call["content"]);
        if is_over {
            self.close(&id, status == "failed", output, changes(call));
            self.tell(json!({ "type": "tool_execution_end" }));
        } else if !output.is_empty() {
            self.tell(json!({ "type": "tool_execution_update", "partialResult": { "content": [{ "type": "text", "text": output }] } }));
        }
    }

    fn close(&mut self, id: &str, failed: bool, output: String, diff: String) {
        self.steps.insert(id.into(), true);
        self.book.result(&mut self.out, id, failed, &output, &diff);
    }

    /// The turn is over, so nothing is at work: what goes on in the background is the agent's to look after.
    fn close_all(&mut self) {
        let left: Vec<String> = self.steps.iter().filter(|(_, over)| !**over).map(|(id, _)| id.clone()).collect();
        for id in left {
            self.close(&id, false, String::new(), String::new());
        }
        self.steps.clear();
        self.names.clear();
        self.drop_open(|_| true);
    }

    // ---- approvals ----

    fn permission(&mut self, request: &Value, params: &Value) {
        let call = &params["toolCall"];
        let options = params["options"].as_array().cloned().unwrap_or_default();
        let raw = &call["rawInput"];
        // Our own tools only do what the user sees, and ask themselves where that is needed.
        let is_ours = self.names.get(text(&call["toolCallId"])).is_some_and(|n| n.strip_prefix(TOOLS).is_some_and(|n| n.starts_with('_')));
        if is_ours || (raw["ServerName"] == TOOLS && call["name"] == "call_mcp_tool") {
            return self.choose(request, &options, &["allow_once", "allow_always"]);
        }
        let call = &self.named(call);
        let (name, args, _) = step_of(call);
        let (tool, wants, detail) = match (text(&call["kind"]), name.as_str()) {
            ("execute", "bash") => ("PowerShell", "run a command".to_string(), command_of(call).to_string()),
            _ if raw["directories"].is_array() => {
                let folders: Vec<&str> = raw["directories"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                (name.as_str(), "go outside the project".into(), format!("{}\n\nin {}", text(&call["title"]), folders.join(", ")))
            }
            ("edit", _) => ("Edit", "change a file".into(), text(&args["path"]).to_string()),
            _ => (name.as_str(), format!("use {}", name.replace('_', " ")), if args.is_object() { format!("{args:#}") } else { text(&call["title"]).into() }),
        };
        self.last += 1;
        let id = format!("approval-{}", self.last);
        // OpenCode would remember that for good, in the whole project.
        let always = options.iter().filter(|_| !self.is_opencode).find(|o| o["kind"] == "allow_always").map(|o| text(&o["name"]).to_string());
        let asked = json!({
            "helper": helper_of(call), "id": id, "method": "approval", "tool": tool, "summary": format!("{} wants to {wants}", self.name), "detail": detail, "diff": changes(call), "session": always,
        });
        self.open.push(Open { id, request: request.clone(), step: text(&call["toolCallId"]).into(), options, form: None });
        self.dialog(asked);
    }

    /// It has questions of its own, or a tool server has.
    fn form(&mut self, request: &Value, params: &Value) {
        let mut form = Form {
            server: self.name.into(), message: text(&params["message"]).into(), url: params["url"].as_str().map(String::from),
            schema: params["requestedSchema"].clone(), ..Default::default()
        };
        if form.is_the_agents() {
            form.message.clear(); // it only says that there are questions
        }
        self.last += 1;
        let id = format!("form-{}", self.last);
        self.out.form(&id, &form, None);
        self.open.push(Open { id, request: request.clone(), step: text(&params["toolCallId"]).into(), options: Vec::new(), form: Some(form) });
    }

    /// The host keeps what starts like this until it is answered.
    fn dialog(&mut self, asked: Value) {
        self.out.0.push(Line::App(format!(r#"{{"type":"extension_ui_request",{}"#, &asked.to_string()[1..])));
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
        for Open { id, request, form, .. } in gone {
            self.answer(&request, if form.is_some() { json!({ "action": "cancel" }) } else { json!({ "outcome": { "outcome": "cancelled" } }) });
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


    fn prompt(&mut self, message: &str, images: Vec<Value>, is_users: bool) {
        self.flush();
        self.book.next_turn();
        let text = (!message.is_empty()).then(|| json!({ "type": "text", "text": message }));
        let content: Vec<Value> = text.into_iter().chain(images).collect();
        self.is_begun |= is_users;
        self.held.push((content, is_users));
        self.send_held();
    }

    fn send_held(&mut self) {
        if !self.open.is_empty() || self.is_settling || (self.is_opencode && self.turns > 0) {
            return;
        }
        let mut held = std::mem::take(&mut self.held);
        if self.is_opencode && !held.is_empty() {
            self.held = held.split_off(1); // one at a time
        }
        for (content, is_users) in held {
            if is_users {
                self.book.user(&mut self.out, &content);
            }
            self.send(content);
        }
    }

    fn send(&mut self, content: Vec<Value>) {
        self.turns += 1;
        if self.turns == 1 {
            self.said.clear();
            self.aborted = false;
            self.tell(json!({ "type": "agent_start" }));
        }
        self.request("session/prompt", json!({ "sessionId": self.own, "prompt": content }), Call::Prompt);
    }

    fn set(&mut self, category: &str, value: &Value, id: &Value) {
        let Some(option) = self.option(category).map(|o| o["id"].clone()) else {
            let why = format!("{} has nothing to choose there.", self.name);
            return self.respond(id, Err(why));
        };
        self.request("session/set_config_option", json!({ "sessionId": self.own, "configId": option, "value": value }), Call::App(id.clone()));
    }
}

impl Translator for Acp {
    fn begin(&mut self) {
        self.request("initialize", json!({
            "protocolVersion": 1, "clientInfo": { "name": "mouse-alerts", "version": env!("CARGO_PKG_VERSION") },
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false, "elicitation": { "form": {}, "url": {} } },
        }), Call::Hello);
    }

    fn heard(&mut self, frame: Value) {
        match (frame["method"].as_str(), &frame["id"]) {
            (Some("session/update"), _) => self.update(&frame["params"]["update"]),
            (Some("session/request_permission"), id) => self.permission(id, &frame["params"]),
            (Some("elicitation/create"), id) => self.form(id, &frame["params"]),
            (Some(_), Value::Null) => {}
            (Some(method), id) => self.out.0.push(Line::Agent(json!({
                "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("{method} isn't supported") },
            }).to_string())),
            (None, id) => {
                let Some(call) = id.as_u64().and_then(|id| self.calls.remove(&id)) else { return };
                let result = if frame["error"].is_null() { Ok(&frame["result"]) } else { Err(&frame["error"]) };
                self.answered(call, result);
            }
        }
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
                let back = std::mem::take(&mut self.held);
                let back: Vec<Value> = back.iter().map(|(c, _)| json!({ "text": text(&c[0]["text"]) })).collect();
                self.drop_open(|_| true);
                self.out.0.push(Line::Agent(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": self.own } }).to_string()));
                self.respond(id, Ok(json!({ "steering": back })));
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
                let Open { request, options, form, .. } = self.open.remove(at);
                self.is_settling = self.turns > 0;
                if let Some(form) = form {
                    return self.answer(&request, form.result(&response(&frame)));
                }
                let kinds: &[&str] = match text(&frame["decision"]) {
                    "session" => &["allow_always", "allow_once"],
                    "allow" => &["allow_once"],
                    _ => &["reject_once", "reject_always"],
                };
                self.choose(&request, &options, kinds);
            }
            "set_event_filter" => {}
            other => {
                let why = format!("{} can't do that ({other}).", self.name);
                self.respond(id, Err(why));
            }
        }
    }

    fn out(&mut self) -> Vec<Line> {
        self.send_held();
        std::mem::take(&mut self.out.0)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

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
            for out in std::mem::take(&mut self.acp.out.0) {
                match out {
                    Line::Agent(l) => agent.push(serde_json::from_str(&l).unwrap()),
                    Line::App(l) => app.push(serde_json::from_str(&l).unwrap()),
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
    fn opencode_s_log_says_why_it_waits() {
        let line = |small, why: &str| format!("level=ERROR message=\"stream error\" small={small} mode=primary error.error=\"{why}\"");
        let limit = "AI_APICallError: Free usage limit reached. Free models work in OpenCode (https://opencode.ai)";
        assert_eq!(trouble(&line(false, limit)).unwrap(), "OpenCode keeps trying, but its model doesn't answer: Free usage limit reached.");
        assert_eq!(trouble(&line(false, "AI_APICallError: Upstream request failed: Endpoint is unavailable.")).unwrap(),
            "OpenCode keeps trying, but its model doesn't answer: Upstream request failed: Endpoint is unavailable.");
        assert!(trouble(&line(true, limit)).is_none() && trouble("level=ERROR message=other").is_none());
    }

    #[test]
    fn opencode_gets_one_message_at_a_time_and_tells_its_steps_later() {
        let dir = std::env::temp_dir().join(format!("acp-{}", uuid::Uuid::new_v4()));
        let setup = Setup { kind: "opencode".into(), file: dir.join("opencode").join("key-1.jsonl"), rule: "Be brief".into(), ..Default::default() };
        let mut t = Test { acp: Acp::new(setup, "key-1", "C:\\Game"), dir };
        t.acp.begin();
        t.agent(json!({ "id": 1, "result": { "agentCapabilities": { "sessionCapabilities": { "resume": {} } } } }));
        assert!(t.sent().0[1]["params"]["_meta"].is_null());
        t.agent(json!({ "id": 2, "result": { "sessionId": "own-1", "configOptions": [] } }));
        t.app(json!({ "type": "prompt", "id": "a", "message": "One" }));
        t.app(json!({ "type": "prompt", "id": "b", "message": "Two" }));
        t.app(json!({ "type": "prompt", "id": "c", "message": "Three" }));
        let prompts = |t: &mut Test| {
            t.acp.send_held();
            t.sent().0.iter().filter(|a| a["method"] == "session/prompt").map(|a| text(&a["params"]["prompt"][0]["text"]).to_string()).collect::<Vec<_>>()
        };
        assert_eq!(prompts(&mut t), ["One"]);
        t.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "s", "title": "bash", "kind": "execute", "status": "pending", "rawInput": {} }));
        t.agent(json!({ "method": "session/request_permission", "id": 9, "params": { "toolCall": { "toolCallId": "s", "title": "npm test", "kind": "execute", "rawInput": { "command": "npm test" } },
            "options": [{ "optionId": "once", "kind": "allow_once" }, { "optionId": "always", "kind": "allow_always", "name": "Always allow" }] } }));
        let asked = t.sent().1.pop().unwrap();
        assert_eq!((text(&asked["detail"]), &asked["session"]), ("npm test", &Value::Null));
        t.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "s", "title": "npm test", "kind": "execute", "status": "in_progress", "rawInput": { "command": "npm test" } }));
        assert!(t.sent().0.is_empty()); // it still waits for the user
        t.app(json!({ "type": "extension_ui_response", "id": asked["id"], "decision": "allow" }));
        t.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "s", "title": "npm test", "kind": "execute", "status": "in_progress", "rawInput": { "command": "npm test" } }));
        t.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "s", "title": "npm test", "status": "completed", "content": [] }));
        // Our own tools go ahead, others that only sound like it don't.
        for (id, name, goes) in [(10, "mouse_alerts_keep_notes", true), (11, "mouse_alertsx_do", false)] {
            t.update(json!({ "sessionUpdate": "tool_call", "toolCallId": name, "title": name, "kind": "other", "status": "pending" }));
            t.agent(json!({ "method": "session/request_permission", "id": id, "params": { "toolCall": { "toolCallId": name, "title": name, "kind": "other" }, "options": [{ "optionId": "once", "kind": "allow_once" }] } }));
            assert_eq!(t.sent().0.iter().any(|a| a["id"] == id), goes);
        }
        t.agent(json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        assert_eq!(prompts(&mut t), ["Two"]);
        t.app(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        assert_eq!(t.sent().1[0]["data"], json!({ "steering": [{ "text": "Three" }] }));
        assert_eq!(t.chat(), ["User One", "Step Running npm test", "User Two"]);
    }

    #[test]
    fn the_user_decides_and_only_our_own_tools_go_ahead() {
        let mut t = Test::ready();
        let ask = |id: &str, call: Value| json!({ "method": "session/request_permission", "id": id, "params": { "toolCall": call,
            "options": [{ "optionId": "y", "kind": "allow_once" }, { "optionId": "n", "kind": "reject_once" }] } });
        let run = json!({ "toolCallId": "r", "name": "run_command", "kind": "execute", "rawInput": { "CommandLine": "rm -r x" } });
        t.agent(ask("7", run.clone()));
        let line = match &t.acp.out.0[0] { Line::App(l) => l.clone(), _ => panic!() };
        assert!(line.starts_with(r#"{"type":"extension_ui_request""#)); // or the host wouldn't keep it
        let (agent, app) = t.sent();
        assert_eq!((agent.len(), text(&app[0]["tool"]), text(&app[0]["detail"])), (0, "PowerShell", "rm -r x"));
        t.app(json!({ "type": "extension_ui_response", "id": app[0]["id"], "decision": "deny" }));
        t.app(json!({ "type": "extension_ui_response", "id": app[0]["id"], "decision": "allow" })); // too late
        let (agent, _) = t.sent();
        assert_eq!((agent.len(), &agent[0]["id"], text(&agent[0]["result"]["outcome"]["optionId"])), (1, &json!("7"), "n"));

        let mcp = |server: &str, name: &str| json!({ "toolCallId": "m", "name": name, "kind": "execute", "rawInput": { "ServerName": server, "ToolName": "message_agent" } });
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
    fn its_questions_reach_the_user() {
        let mut t = Test::ready();
        t.app(json!({ "type": "prompt", "id": "1", "message": "Ask me" }));
        t.sent();
        let form = json!({ "method": "elicitation/create", "id": "f1", "params": { "toolCallId": "q", "mode": "form", "message": "The agent has 1 question.", "requestedSchema": { "properties": {
            "q1": { "type": "string", "title": "Which fruit?", "oneOf": [{ "const": "1", "title": "apple" }, { "const": "2", "title": "pear" }] }, "q1_other": { "type": "string" } } } } });
        t.agent(form.clone());
        t.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "q", "name": "ask_question", "status": "in_progress" }));
        let (agent, app) = t.sent();
        assert_eq!((agent.len(), text(&app[0]["method"]), text(&app[0]["questions"][0]["question"]), text(&app[0]["detail"])), (0, "questions", "Which fruit?", ""));
        t.app(json!({ "type": "extension_ui_response", "id": app[0]["id"], "answers": ["pear"] }));
        assert_eq!(t.sent().0[0], json!({ "jsonrpc": "2.0", "id": "f1", "result": { "action": "accept", "content": { "q1": "2" } } }));
        // It gave up on it.
        t.agent(form);
        t.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "q", "name": "ask_question", "status": "failed" }));
        assert_eq!(t.sent().0[0]["result"], json!({ "action": "cancel" }));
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
        let part = |path: &str, new: &str| json!({ "type": "diff", "path": path, "oldText": null, "newText": new });
        assert_eq!(changes(&json!({ "content": [part("a", "1"), part("a", "2")] })), "+1\n+2");
        assert_eq!(changes(&json!({ "content": [part("a", "1"), part("b", "2")] })), "a\n+1\n\nb\n+2");
        assert_eq!(changes(&json!({ "content": [] })), "");
    }
}
