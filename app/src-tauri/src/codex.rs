//! Codex without a terminal: `codex app-server`, as its editor extensions run it, a line of JSON per message both ways.
//! It is the user's own program, with their own login and settings. See `kinds.rs` for what this translates.

use std::collections::HashMap;

use protocol::form::Form;
use serde_json::{json, Value};

use crate::book::Book;
use crate::kinds::{not_logged_in, response, text, Line, Out, Setup, Translator, TOOLS};

pub const ARGS: &[&str] = &["app-server"];
const OUTPUT_CHARS: usize = 20_000;
/// Our hire card waits for the user.
const TOOL_SECS: u32 = 3600;

/// What an answer of it is to.
enum Call {
    Hello,
    Models,
    Thread,
    /// A message that starts a turn.
    Start,
    /// One for the turn that goes on, by our id of it.
    Steer(String),
    Quiet,
}

/// Something the user hasn't answered.
struct Open {
    id: String,
    /// Its own id of it.
    request: Value,
    /// The helper that asks, by the id of its chat; empty for the agent itself.
    helper: String,
    asked: Asked,
}

enum Asked {
    Approval,
    /// These permissions.
    Permissions(Value),
    /// From another tool server.
    Server(Form),
    /// The ids of its questions.
    Questions(Vec<Value>),
}

pub struct Codex {
    setup: Setup,
    key: String,
    folder: String,
    book: Book,
    /// What Codex calls this chat.
    own: Option<String>,
    is_ready: bool,
    failed: Option<String>,
    /// What the app asked before it was ready.
    early: Vec<Value>,
    calls: HashMap<u64, Call>,
    last: u64,
    working: bool,
    /// What it is at, once it told us.
    turn: Option<String>,
    /// The user stopped it before it did.
    stopping: bool,
    /// What the user wrote that it hasn't read, by our id. `None`: not the user's.
    sent: HashMap<String, Option<Vec<Value>>>,
    /// Those of them that went into a turn that was going on, first to last.
    steered: Vec<String>,
    /// Those that wait for `turn`.
    held: Vec<(String, Vec<Value>)>,
    /// The last thing it said, for the alert.
    said: String,
    /// What there is of the message it is writing.
    writing: String,
    /// What the running command puts out.
    output: String,
    /// The files it wants to change, by step.
    files: HashMap<String, String>,
    /// What its helpers are called, by the ids of their chats.
    helpers: HashMap<String, String>,
    /// Its steps that aren't over.
    steps: Vec<String>,
    open: Vec<Open>,
    models: Vec<Value>,
    model: String,
    level: String,
    title: String,
    /// The user has said something, so what it calls the chat is about that.
    is_begun: bool,
    /// How full its memory is, in percent.
    full: f64,
    out: Out,
}

fn short(words: &str) -> String {
    match words.char_indices().nth(OUTPUT_CHARS) {
        Some((end, _)) => format!("{}\n… and more", &words[..end]),
        None => words.into(),
    }
}

/// A command without the shell around it.
fn command_of(item: &Value) -> String {
    let parts: Vec<&str> = item["commandActions"].as_array().into_iter().flatten().filter_map(|a| a["command"].as_str()).collect();
    if parts.is_empty() { text(&item["command"]).into() } else { parts.join("\n") }
}

/// What it wants to run, for the user to approve: the command as it is, only without the shell that runs it.
fn asked_command(params: &Value) -> String {
    let command = text(&params["command"]);
    let is_shell = |start: &str| start.contains("powershell") || start.contains("pwsh");
    let inner = command.split_once(" -Command ").filter(|(start, _)| is_shell(&start.to_lowercase())).map_or(command, |(_, rest)| rest.trim());
    let bare = ['"', '\''].iter().find_map(|q| inner.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(inner);
    if bare.is_empty() { command_of(params) } else { bare.into() }
}

/// What more it may do with `permissions`, a line for each.
fn access(permissions: &Value) -> String {
    let mut all = Vec::new();
    if permissions["network"]["enabled"] == true {
        all.push("use the internet".to_string());
    }
    let files = &permissions["fileSystem"];
    for (key, may) in [("read", "read"), ("write", "change")] {
        all.extend(files[key].as_array().into_iter().flatten().map(|p| format!("{may} {}", text(p))));
    }
    for entry in files["entries"].as_array().into_iter().flatten() {
        let path = &entry["path"];
        let place = [&path["path"], &path["pattern"], &path["value"]["kind"]].into_iter().find_map(Value::as_str).unwrap_or("something");
        all.push(format!("{} {place}", match text(&entry["access"]) { "write" => "change", "deny" => "not touch", _ => "read" }));
    }
    if all.is_empty() { format!("{permissions:#}") } else { all.join("\n") }
}

/// Whether `error` says that there is no login, or none that works.
fn needs_login(error: &Value) -> bool {
    let info = &error["codexErrorInfo"];
    info == "unauthorized" || info.as_object().is_some_and(|o| o.values().any(|v| v["httpStatusCode"] == 401)) || text(&error["message"]).contains("unauthorized (401)")
}

/// A change with `+`, `-` or a space in front of each line.
fn diff_of(change: &Value) -> String {
    let diff = text(&change["diff"]);
    let all = |sign: char| diff.lines().map(|l| format!("{sign}{l}")).collect::<Vec<_>>().join("\n");
    match text(&change["kind"]["type"]) {
        "add" => all('+'),
        "delete" => all('-'),
        _ => diff.lines().filter(|l| !l.starts_with("@@")).collect::<Vec<_>>().join("\n"),
    }
}

/// What a step is, as OMP would have it: the tool and what it was given. `None` for what isn't one.
fn step_of(item: &Value) -> Option<(String, Value)> {
    Some(match text(&item["type"]) {
        "commandExecution" => ("bash".into(), json!({ "command": command_of(item) })),
        "fileChange" => {
            let paths: Vec<&str> = item["changes"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).collect();
            ("edit".into(), json!({ "path": paths.join(", ") }))
        }
        "mcpToolCall" | "dynamicToolCall" => (text(&item["tool"]).into(), item["arguments"].clone()),
        "webSearch" => ("web_search".into(), json!({ "query": item["query"] })),
        "imageView" => ("read".into(), json!({ "path": item["path"] })),
        "imageGeneration" => ("generate_image".into(), json!({})),
        "collabAgentToolCall" => (text(&item["tool"]).into(), json!({ "prompt": item["prompt"] })),
        _ => return None,
    })
}

impl Codex {
    pub fn new(setup: Setup, key: &str, folder: &str) -> Self {
        let (book, before) = Book::open(&setup.file);
        Self {
            setup, key: key.into(), folder: folder.into(), book, is_begun: before.own.is_some(), own: before.own, is_ready: false, failed: None,
            early: Vec::new(), calls: HashMap::new(), last: 0, working: false, turn: None, stopping: false, sent: HashMap::new(), steered: Vec::new(), held: Vec::new(),
            said: String::new(), writing: String::new(), output: String::new(), files: HashMap::new(), helpers: HashMap::new(), steps: Vec::new(), open: Vec::new(), models: Vec::new(),
            model: String::new(), level: String::new(), title: before.title, full: 0.0, out: Out::default(),
        }
    }

    fn request(&mut self, method: &str, params: Value, call: Call) {
        self.last += 1;
        self.calls.insert(self.last, call);
        self.out.agent(json!({ "id": self.last, "method": method, "params": params }));
    }

    fn open_thread(&mut self) {
        let brief = self.setup.brief.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let more = [brief.as_deref().unwrap_or_default(), &self.setup.rule].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        let mut params = json!({ "cwd": self.folder });
        if !more.is_empty() {
            params["developerInstructions"] = json!(more);
        }
        if let Some((exe, args)) = self.setup.tools(&self.key, &self.folder) {
            // They only do what the user sees, and ask themselves where that is needed.
            params["config"]["mcp_servers"][TOOLS] =
                json!({ "command": exe, "args": args, "tool_timeout_sec": TOOL_SECS, "default_tools_approval_mode": "approve" });
        }
        match &self.own {
            Some(own) => {
                (params["threadId"], params["excludeTurns"]) = (json!(own), json!(true));
                self.request("thread/resume", params, Call::Thread);
            }
            None => self.request("thread/start", params, Call::Thread),
        }
    }

    fn answered(&mut self, call: Call, result: Result<&Value, String>) {
        match (call, result) {
            (Call::Hello, Ok(_)) => {
                self.out.agent(json!({ "method": "initialized" }));
                self.request("model/list", json!({}), Call::Models);
                self.open_thread();
            }
            (Call::Models, Ok(models)) => {
                self.models = models["data"].as_array().cloned().unwrap_or_default();
                self.out.tell(json!({ "type": "config_update" }));
            }
            (Call::Thread, Ok(thread)) => {
                (self.model, self.level) = (text(&thread["model"]).into(), text(&thread["reasoningEffort"]).into());
                if self.own.is_none() {
                    let own = text(&thread["thread"]["id"]);
                    self.own = Some(own.into());
                    self.book.begin(&mut self.out, &self.key, &self.folder, own);
                }
                self.is_ready = true;
                if let Some(opener) = self.setup.opener.take() {
                    self.send(vec![json!({ "type": "text", "text": opener })], false);
                }
                self.catch_up();
            }
            (Call::Hello | Call::Thread, Err(why)) => {
                self.failed = Some(why);
                self.catch_up();
            }
            (Call::Start, Err(why)) => self.ended(Some(&why), false),
            // That turn was just over.
            (Call::Steer(id), Err(_)) => {
                if let Some(content) = self.sent.remove(&id).flatten() {
                    if self.working && self.turn.is_none() { self.hold(id, content) } else { self.start(id, content) }
                }
            }
            _ => {}
        }
    }

    fn catch_up(&mut self) {
        for asked in std::mem::take(&mut self.early) {
            self.asked(asked);
        }
    }

    // ---- what it says ----

    fn works(&mut self) {
        if !self.working {
            self.working = true;
            self.said.clear();
            self.book.next_turn();
            self.out.tell(json!({ "type": "agent_start" }));
        }
    }

    fn message(&mut self, kind: &str) {
        self.out.tell(json!({ "type": kind, "message": { "role": "assistant" } }));
    }

    fn update(&mut self, what: Value) {
        self.out.tell(json!({ "type": "message_update", "assistantMessageEvent": what }));
    }

    fn told(&mut self, method: &str, params: &Value) {
        let item = &params["item"];
        // Its helpers are chats of their own.
        if let Some(helper) = params["threadId"].as_str().filter(|id| Some(*id) != self.own.as_deref()) {
            match method {
                "item/started" => self.note_files(item),
                "item/completed" => drop(self.files.remove(text(&item["id"]))),
                "turn/completed" => self.drop_open(|o| o.helper == helper),
                "serverRequest/resolved" => self.drop_open(|o| o.request == params["requestId"]),
                _ => {}
            }
            return;
        }
        match method {
            "thread/started" => {
                let thread = &params["thread"];
                if let Some(name) = [&thread["agentNickname"], &thread["agentRole"], &thread["name"]].into_iter().find_map(Value::as_str) {
                    self.helpers.insert(text(&thread["id"]).into(), name.into());
                }
            }
            "error" if params["willRetry"] == true => {
                let message = format!("Codex keeps trying: {}", text(&params["error"]["message"]));
                self.out.tell(json!({ "type": "notice", "level": "error", "message": message }));
            }
            "turn/started" => {
                let turn = text(&params["turn"]["id"]).to_string();
                self.works();
                if std::mem::take(&mut self.stopping) {
                    self.request("turn/interrupt", json!({ "threadId": self.own, "turnId": turn }), Call::Quiet);
                }
                self.turn = Some(turn);
                for (id, content) in std::mem::take(&mut self.held) {
                    self.steer(id, content);
                }
            }
            "turn/completed" => {
                let turn = &params["turn"];
                let why = turn["error"]["message"].as_str().or((turn["status"] == "failed").then_some("Something went wrong."));
                if needs_login(&turn["error"]) && self.working {
                    let message = not_logged_in("Codex");
                    self.out.tell(json!({ "type": "notice", "level": "error", "message": message }));
                    self.ended(Some(&message), false);
                } else {
                    self.ended(why, turn["status"] == "interrupted");
                }
            }
            "item/started" => self.begun(item),
            "item/completed" => self.done(item),
            "item/agentMessage/delta" => {
                self.writing.push_str(text(&params["delta"]));
                self.update(json!({ "type": "text_delta", "delta": params["delta"] }));
            }
            "item/reasoning/summaryTextDelta" => self.update(json!({ "type": "thinking_delta", "delta": params["delta"] })),
            "item/commandExecution/outputDelta" => {
                self.output.push_str(text(&params["delta"]));
                let output = short(&self.output);
                self.out.tell(json!({ "type": "tool_execution_update", "partialResult": { "content": [{ "type": "text", "text": output }] } }));
            }
            "turn/plan/updated" => {
                let tasks: Vec<Value> = params["plan"].as_array().into_iter().flatten().map(|s| json!({
                    "content": s["step"], "status": if s["status"] == "inProgress" { "in_progress" } else { text(&s["status"]) },
                })).collect();
                self.book.todos(&mut self.out, json!(tasks));
            }
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                if let (Some(used), Some(size @ 1..)) = (usage["last"]["totalTokens"].as_f64(), usage["modelContextWindow"].as_u64()) {
                    self.full = used * 100.0 / size as f64;
                }
            }
            "thread/settings/updated" => {
                let now = &params["threadSettings"];
                self.model = text(&now["model"]).into();
                self.level = now["effort"].as_str().unwrap_or(&self.level).into();
                self.out.tell(json!({ "type": "config_update" }));
            }
            "thread/name/updated" if self.is_begun => {
                if let Some(title) = params["threadName"].as_str().filter(|t| !t.is_empty() && *t != self.title) {
                    self.title = title.into();
                    self.book.title(&mut self.out, title);
                    self.out.tell(json!({ "type": "session_info_update" }));
                }
            }
            "serverRequest/resolved" => self.drop_open(|o| o.request == params["requestId"]),
            _ => {}
        }
    }

    fn begun(&mut self, item: &Value) {
        match text(&item["type"]) {
            "agentMessage" => {
                self.message("message_start");
                self.update(json!({ "type": "text_start" }));
            }
            "reasoning" => {
                self.message("message_start");
                self.update(json!({ "type": "thinking_start" }));
            }
            "contextCompaction" => self.out.tell(json!({ "type": "auto_compaction_start" })),
            _ => {
                let Some((tool, args)) = step_of(item) else { return };
                let id = text(&item["id"]);
                self.note_files(item);
                self.output.clear();
                self.steps.push(id.into());
                self.book.step(&mut self.out, id, &tool, &args, None);
                self.out.tell(json!({ "type": "tool_execution_start" }));
            }
        }
    }

    /// It may ask whether it can make these changes.
    fn note_files(&mut self, item: &Value) {
        if let Some(changes) = item["changes"].as_array() {
            let all: Vec<String> = changes.iter().map(|c| format!("{}\n{}", text(&c["path"]), diff_of(c))).collect();
            self.files.insert(text(&item["id"]).into(), all.join("\n\n"));
        }
    }

    fn done(&mut self, item: &Value) {
        let id = text(&item["id"]);
        match text(&item["type"]) {
            // Now it has read that.
            "userMessage" => {
                if let Some(Some(content)) = item["clientId"].as_str().and_then(|id| self.sent.remove(id)) {
                    self.book.user(&mut self.out, &content);
                }
            }
            "agentMessage" => {
                self.writing.clear();
                let words = text(&item["text"]);
                if !words.trim().is_empty() {
                    self.book.words(&mut self.out, words);
                    self.said = words.into();
                }
                self.message("message_end");
            }
            "reasoning" => self.message("message_end"),
            "contextCompaction" => self.out.tell(json!({ "type": "auto_compaction_end" })),
            _ => {
                if step_of(item).is_none() {
                    return;
                }
                // One that was over at once is only told here.
                if !self.steps.iter().any(|s| s == id) {
                    self.begun(item);
                }
                self.steps.retain(|s| s != id);
                self.files.remove(id);
                let output = item["aggregatedOutput"].as_str().map(String::from).or_else(|| {
                    let parts = item["result"]["content"].as_array().or(item["contentItems"].as_array())?;
                    Some(parts.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"))
                }).or_else(|| item["error"]["message"].as_str().map(String::from)).unwrap_or_default();
                let diff: Vec<String> = item["changes"].as_array().into_iter().flatten().map(diff_of).collect();
                let failed = matches!(text(&item["status"]), "failed" | "declined");
                self.book.result(&mut self.out, id, failed, &short(&output), &diff.join("\n"));
                self.out.tell(json!({ "type": "tool_execution_end" }));
            }
        }
    }

    fn ended(&mut self, why: Option<&str>, aborted: bool) {
        if !self.working {
            return;
        }
        // It was stopped halfway.
        let half = std::mem::take(&mut self.writing);
        if !half.trim().is_empty() {
            self.book.words(&mut self.out, &half);
            self.message("message_end");
            self.said = half;
        }
        if let Some(why) = why.filter(|_| !aborted) {
            self.said = format!("Codex stopped with an error: {why}");
            self.book.words(&mut self.out, &self.said);
        }
        for id in std::mem::take(&mut self.steps) {
            self.book.result(&mut self.out, &id, false, "", "");
        }
        (self.working, self.turn, self.stopping) = (false, None, false);
        self.steered.clear();
        // A helper goes on, so it still needs its answer.
        self.drop_open(|o| o.helper.is_empty());
        self.out.tell(json!({ "type": "agent_end", "isTerminal": true, "last": self.said, "aborted": aborted }));
        for (id, content) in std::mem::take(&mut self.held) {
            if self.working { self.hold(id, content) } else { self.start(id, content) }
        }
    }

    // ---- what it asks ----

    fn wants(&mut self, request: &Value, method: &str, params: &Value) {
        let id = format!("ask-{request}");
        let helper = params["threadId"].as_str().filter(|t| Some(*t) != self.own.as_deref()).unwrap_or_default().to_string();
        let called = (!helper.is_empty()).then(|| self.helpers.get(&helper).cloned().unwrap_or_else(|| "Helper".into()));
        let approval = |me: &mut Self, asked: Asked, tool: &str, summary: String, detail: String, diff: String, session: &str| {
            me.out.dialog(json!({ "id": id, "method": "approval", "tool": tool, "summary": summary, "detail": detail, "diff": diff, "session": session, "helper": called }));
            me.open.push(Open { id: id.clone(), request: request.clone(), helper: helper.clone(), asked });
        };
        let because = |wants: &str| params["reason"].as_str().filter(|r| !r.is_empty()).map_or_else(|| format!("Codex wants to {wants}"), String::from);
        match method {
            "item/commandExecution/requestApproval" => {
                let offers = params["availableDecisions"].as_array().is_none_or(|all| all.iter().any(|d| d == "acceptForSession"));
                let session = if offers { "this same command" } else { "" };
                if let Some(host) = params["networkApprovalContext"]["host"].as_str() {
                    return approval(self, Asked::Approval, "Internet", because(&format!("reach {host}")), host.into(), String::new(), session);
                }
                let mut detail = asked_command(params);
                if let Some(cwd) = params["cwd"].as_str().filter(|c| *c != self.folder) {
                    detail += &format!("\n\nin {cwd}");
                }
                if params["additionalPermissions"].is_object() {
                    detail += &format!("\n\nand may:\n{}", access(&params["additionalPermissions"]));
                }
                approval(self, Asked::Approval, "PowerShell", because("run a command"), detail, String::new(), session);
            }
            "item/fileChange/requestApproval" => {
                let files = self.files.get(text(&params["itemId"])).cloned().unwrap_or_default();
                let folder = params["grantRoot"].as_str().map(|r| format!("and anything else in {r}")).unwrap_or_default();
                approval(self, Asked::Approval, "Edit", because("change files"), folder, files, "changing these files");
            }
            "item/permissions/requestApproval" => {
                let wanted = &params["permissions"];
                approval(self, Asked::Permissions(wanted.clone()), "Permissions", because("get more access"), access(wanted), String::new(), "that access");
            }
            "mcpServer/elicitation/request" if matches!(text(&params["mode"]), "form" | "url") => {
                let form = Form {
                    server: text(&params["serverName"]).into(), message: text(&params["message"]).into(),
                    url: params["url"].as_str().map(String::from), schema: params["requestedSchema"].clone(), ..Default::default()
                };
                let about = &params["_meta"];
                if about["codex_approval_kind"] != "mcp_tool_call" {
                    self.out.form(&id, &form, called);
                    return self.open.push(Open { id, request: request.clone(), helper, asked: Asked::Server(form) });
                }
                // It wants to use a tool of that server.
                let given = &about["tool_params"];
                let detail = if given.as_object().is_some_and(|g| !g.is_empty()) { format!("{}\n\n{given:#}", form.message) } else { form.message.clone() };
                let offers = about["persist"] == "session" || about["persist"].as_array().is_some_and(|p| p.iter().any(|k| k == "session"));
                let (server, session) = (form.server.clone(), if offers { "this tool" } else { "" });
                approval(self, Asked::Server(form), &server, format!("Codex wants to use {server}"), detail, String::new(), session);
            }
            "mcpServer/elicitation/request" => {
                self.out.agent(json!({ "id": request, "result": { "action": "decline", "content": null, "_meta": null } }));
                self.out.tell(json!({ "type": "notice", "level": "error",
                    "message": format!("{} asked for something that can only be filled in in Codex itself: {}", text(&params["serverName"]), text(&params["message"])) }));
            }
            "item/tool/requestUserInput" => {
                let all = params["questions"].as_array().cloned().unwrap_or_default();
                let questions: Vec<Value> = all.iter().map(|q| json!({
                    "question": q["question"], "secret": q["isSecret"] == true, "options": q["options"].as_array().into_iter().flatten()
                        .map(|o| json!({ "label": o["label"], "description": o["description"].as_str().unwrap_or_default() })).collect::<Vec<_>>(),
                })).collect();
                self.out.dialog(json!({ "id": id, "method": "questions", "questions": questions, "helper": called }));
                let asked = Asked::Questions(all.iter().map(|q| q["id"].clone()).collect());
                self.open.push(Open { id, request: request.clone(), helper, asked });
            }
            _ => self.out.agent(json!({ "id": request, "error": { "code": -32601, "message": format!("{method} isn't supported") } })),
        }
    }

    fn reply(&mut self, frame: &Value) {
        let Some(at) = self.open.iter().position(|o| frame["id"] == o.id.as_str()) else { return };
        let Open { request, asked, .. } = self.open.remove(at);
        let decision = text(&frame["decision"]);
        let is_yes = matches!(decision, "allow" | "session");
        let result = match asked {
            Asked::Approval => json!({ "decision": match decision { "session" => "acceptForSession", "allow" => "accept", _ => "decline" } }),
            Asked::Permissions(wanted) => {
                // Only what it asked for: a `null` in there is nothing.
                let given: serde_json::Map<String, Value> = wanted.as_object().into_iter().flatten()
                    .filter(|(_, v)| is_yes && !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
                json!({ "permissions": given, "scope": if decision == "session" { "session" } else { "turn" } })
            }
            Asked::Server(form) => {
                let mut result = form.result(&response(frame));
                result["_meta"] = if decision == "session" { json!({ "persist": "session" }) } else { Value::Null };
                if result["content"].is_null() {
                    result["content"] = Value::Null; // it wants to see that
                }
                result
            }
            Asked::Questions(ids) => {
                let answers: serde_json::Map<String, Value> = ids.iter().zip(frame["answers"].as_array().into_iter().flatten())
                    .map(|(id, answer)| (text(id).to_string(), json!({ "answers": [answer] }))).collect();
                json!({ "answers": answers })
            }
        };
        self.out.agent(json!({ "id": request, "result": result }));
    }

    /// These are out of date: take them off the screen.
    fn drop_open(&mut self, which: impl Fn(&Open) -> bool) {
        let (gone, open): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open).into_iter().partition(|o| which(o));
        self.open = open;
        for Open { id, .. } in gone {
            self.out.withdraw(&id);
        }
    }

    // ---- what the app asks ----

    /// `is_users`: else the user doesn't see it.
    fn send(&mut self, content: Vec<Value>, is_users: bool) {
        let id = uuid::Uuid::new_v4().to_string();
        self.is_begun |= is_users;
        match (self.working, &self.turn) {
            (true, Some(_)) => self.steer(id, content),
            (true, None) => self.hold(id, content),
            _ => {
                self.start(id.clone(), content);
                if !is_users {
                    self.sent.insert(id, None);
                }
            }
        }
    }

    /// As Codex takes it.
    fn input(content: &[Value]) -> Vec<Value> {
        content.iter().map(|part| match part["type"].as_str() {
            Some("image") => json!({ "type": "image", "url": format!("data:{};base64,{}", text(&part["mimeType"]), text(&part["data"])) }),
            _ => json!({ "type": "text", "text": part["text"], "text_elements": [] }),
        }).collect()
    }

    fn start(&mut self, id: String, content: Vec<Value>) {
        self.works();
        let mut params = json!({ "threadId": self.own, "clientUserMessageId": id, "input": Self::input(&content) });
        // From then on it goes on with those.
        for (key, chosen) in [("model", &self.model), ("effort", &self.level)] {
            if !chosen.is_empty() {
                params[key] = json!(chosen);
            }
        }
        self.sent.insert(id, Some(content));
        self.request("turn/start", params, Call::Start);
    }

    fn steer(&mut self, id: String, content: Vec<Value>) {
        let params = json!({ "threadId": self.own, "expectedTurnId": self.turn, "clientUserMessageId": id, "input": Self::input(&content) });
        self.sent.insert(id.clone(), Some(content));
        self.steered.push(id.clone());
        self.request("turn/steer", params, Call::Steer(id));
    }

    fn hold(&mut self, id: String, content: Vec<Value>) {
        self.held.push((id, content));
    }

    fn row(&self) -> Option<&Value> {
        self.models.iter().find(|m| m["model"] == self.model.as_str())
    }

    fn state(&self) -> Value {
        let row = self.row();
        let levels: Vec<&Value> = row.and_then(|m| m["supportedReasoningEfforts"].as_array()).into_iter().flatten().map(|e| &e["reasoningEffort"]).collect();
        json!({
            "sessionId": self.key, "sessionName": self.title, "isStreaming": self.working, "contextUsage": { "percent": self.full },
            "configuredThinkingLevel": self.level, "thinkingLevels": levels,
            "model": { "provider": "Codex", "id": self.model, "name": row.map_or(json!(self.model), |m| m["displayName"].clone()) },
        })
    }
}

impl Translator for Codex {
    fn begin(&mut self) {
        self.request("initialize", json!({
            "clientInfo": { "name": "mouse_alerts", "title": "Mouse Alerts", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": { "experimentalApi": true },
        }), Call::Hello);
    }

    fn heard(&mut self, frame: Value) {
        match (frame["method"].as_str(), &frame["id"]) {
            (Some(method), Value::Null) => self.told(method, &frame["params"]),
            (Some(method), id) => self.wants(id, method, &frame["params"]),
            (None, id) => {
                let Some(call) = id.as_u64().and_then(|id| self.calls.remove(&id)) else { return };
                let error = frame["error"].is_object().then(|| frame["error"]["message"].as_str().unwrap_or("Something went wrong.").to_string());
                self.answered(call, error.map_or(Ok(&frame["result"]), Err));
            }
        }
    }

    fn asked(&mut self, frame: Value) {
        let id = &frame["id"];
        if let Some(why) = &self.failed {
            return self.out.respond(id, Err(why.clone()));
        }
        if !self.is_ready {
            return self.early.push(frame);
        }
        let done = match text(&frame["type"]) {
            "get_state" => Ok(self.state()),
            "get_available_commands" => Ok(json!({ "commands": [{ "name": "compact", "description": "Sum the chat up, to make room in its memory" }] })),
            "prompt" => {
                let message = text(&frame["message"]);
                if message.trim() == "/compact" {
                    self.request("thread/compact/start", json!({ "threadId": self.own }), Call::Quiet);
                } else {
                    let words = (!message.is_empty()).then(|| json!({ "type": "text", "text": message }));
                    self.send(words.into_iter().chain(frame["images"].as_array().into_iter().flatten().cloned()).collect(), true);
                }
                Ok(json!({}))
            }
            "set_session_name" => {
                self.title = text(&frame["name"]).into();
                self.book.title(&mut self.out, &self.title);
                self.request("thread/name/set", json!({ "threadId": self.own, "name": self.title }), Call::Quiet);
                Ok(json!({}))
            }
            "abort_and_restore_queue" => {
                self.drop_open(|o| o.helper.is_empty());
                match &self.turn {
                    Some(turn) => self.request("turn/interrupt", json!({ "threadId": self.own, "turnId": turn }), Call::Quiet),
                    None => self.stopping = self.working,
                }
                // Also what it was sent but hasn't read: it forgets that.
                let unread: Vec<String> = self.steered.drain(..).filter(|id| self.sent.contains_key(id)).collect();
                let unread = unread.iter().filter_map(|id| self.sent.remove(id).flatten()).collect::<Vec<_>>();
                let back = unread.into_iter().chain(std::mem::take(&mut self.held).into_iter().map(|(_, content)| content));
                Ok(json!({ "steering": back.map(|c| json!({ "text": text(&c[0]["text"]) })).collect::<Vec<_>>() }))
            }
            "get_model_picker" => Ok(json!({ "rows": self.models.iter().map(|m| json!({
                "provider": "Codex", "id": m["model"], "name": m["displayName"], "current": m["model"] == self.model.as_str(),
            })).collect::<Vec<_>>() })),
            "set_model" => {
                self.model = text(&frame["modelId"]).into();
                // Not every model has every level.
                let row = self.row().cloned().unwrap_or_default();
                if row["supportedReasoningEfforts"].as_array().is_some_and(|all| all.iter().all(|e| e["reasoningEffort"] != self.level.as_str())) {
                    self.level = text(&row["defaultReasoningEffort"]).into();
                }
                Ok(json!({}))
            }
            "set_thinking_level" => {
                self.level = text(&frame["level"]).into();
                Ok(json!({}))
            }
            "extension_ui_response" => return self.reply(&frame),
            "set_event_filter" => return,
            other => Err(format!("Codex can't do that ({other}).")),
        };
        self.out.respond(id, done);
    }

    fn out(&mut self) -> Vec<Line> {
        std::mem::take(&mut self.out.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Test {
        codex: Codex,
        dir: std::path::PathBuf,
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Test {
        /// One that has started.
        fn ready() -> Self {
            let dir = std::env::temp_dir().join(format!("codex-{}", uuid::Uuid::new_v4()));
            let setup = Setup { kind: "codex".into(), file: dir.join("codex").join("key-1.jsonl"), ..Default::default() };
            let mut t = Self { codex: Codex::new(setup, "key-1", "C:\\Game"), dir };
            t.codex.begin();
            t.agent(json!({ "id": 1, "result": {} }));
            t.agent(json!({ "id": 2, "result": { "data": [
                { "model": "sol", "displayName": "Sol", "defaultReasoningEffort": "low", "supportedReasoningEfforts": [{ "reasoningEffort": "low" }, { "reasoningEffort": "ultra" }] },
                { "model": "luna", "displayName": "Luna", "defaultReasoningEffort": "medium", "supportedReasoningEfforts": [{ "reasoningEffort": "medium" }] },
            ] } }));
            t.agent(json!({ "id": 3, "result": { "thread": { "id": "own-1" }, "model": "sol", "reasoningEffort": "ultra" } }));
            t.sent();
            t
        }

        fn agent(&mut self, frame: Value) {
            self.codex.heard(frame);
        }

        fn tell(&mut self, method: &str, mut params: Value) {
            params["threadId"] = json!("own-1");
            self.agent(json!({ "method": method, "params": params }));
        }

        fn say(&mut self, words: &str) {
            self.codex.asked(json!({ "type": "prompt", "id": "p", "message": words }));
        }

        /// What went to the agent, and to the app, since last time.
        fn sent(&mut self) -> (Vec<Value>, Vec<Value>) {
            let (mut agent, mut app) = (Vec::new(), Vec::new());
            for line in self.codex.out() {
                match line {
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
    fn a_turn_is_told_and_written_down() {
        let mut t = Test::ready();
        t.say("Fix it");
        let (agent, _) = t.sent();
        let params = &agent[0]["params"];
        assert_eq!((text(&agent[0]["method"]), &params["model"], &params["effort"]), ("turn/start", &json!("sol"), &json!("ultra")));
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        t.tell("item/completed", json!({ "item": { "type": "userMessage", "id": "u", "clientId": params["clientUserMessageId"] } }));
        let run = json!({ "type": "commandExecution", "id": "c", "command": "pwsh -Command 'npm test'", "commandActions": [{ "command": "npm test" }] });
        t.tell("item/started", json!({ "item": run }));
        let mut over = run.clone();
        (over["status"], over["aggregatedOutput"]) = (json!("failed"), json!("1 failed"));
        t.tell("item/completed", json!({ "item": over }));
        t.tell("item/started", json!({ "item": { "type": "agentMessage", "id": "m" } }));
        t.tell("item/agentMessage/delta", json!({ "delta": "Done" }));
        t.tell("item/completed", json!({ "item": { "type": "agentMessage", "id": "m", "text": "Done" } }));
        // A helper's own chat.
        t.agent(json!({ "method": "turn/completed", "params": { "threadId": "other", "turn": {} } }));
        t.tell("thread/tokenUsage/updated", json!({ "tokenUsage": { "last": { "totalTokens": 50 }, "modelContextWindow": 200 } }));
        t.tell("turn/completed", json!({ "turn": { "status": "completed" } }));
        let (_, app) = t.sent();
        assert_eq!(kinds(&app), ["tool_execution_start", "tool_execution_end", "message_start", "message_update", "message_update", "message_end", "agent_end"]);
        assert_eq!(text(&app.last().unwrap()["last"]), "Done");
        assert_eq!(t.chat(), ["User Fix it", "Step! Running npm test", "Agent Done"]);
        t.codex.asked(json!({ "type": "get_state", "id": "s" }));
        let state = &t.sent().1[0]["data"];
        assert_eq!((text(&state["model"]["name"]), &state["thinkingLevels"], state["contextUsage"]["percent"].as_f64()), ("Sol", &json!(["low", "ultra"]), Some(25.0)));
    }

    #[test]
    fn a_message_while_it_works_goes_into_the_same_turn() {
        let mut t = Test::ready();
        t.say("One");
        t.say("Two"); // it hasn't told us its turn yet
        assert_eq!(t.sent().0.len(), 1);
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        let (agent, _) = t.sent();
        assert_eq!((text(&agent[0]["method"]), &agent[0]["params"]["expectedTurnId"]), ("turn/steer", &json!("t1")));
        // Too late for that turn: it starts the next one.
        t.tell("turn/completed", json!({ "turn": { "status": "completed" } }));
        t.agent(json!({ "id": agent[0]["id"], "error": { "message": "no active turn" } }));
        let (agent, app) = t.sent();
        assert_eq!((text(&agent[0]["method"]), text(&agent[0]["params"]["input"][0]["text"])), ("turn/start", "Two"));
        assert_eq!(kinds(&app), ["agent_end", "agent_start"]);
    }

    #[test]
    fn stops_also_before_it_has_begun() {
        let mut t = Test::ready();
        t.say("One");
        t.say("Two");
        t.codex.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        let (agent, app) = t.sent();
        assert!(agent.iter().all(|a| a["method"] != "turn/interrupt"));
        assert_eq!(app.last().unwrap()["data"], json!({ "steering": [{ "text": "Two" }] }));
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        assert_eq!(t.sent().0[0]["params"]["turnId"], "t1");
        t.tell("turn/completed", json!({ "turn": { "status": "interrupted" } }));
        assert_eq!(t.sent().1.last().unwrap()["aborted"], true);
    }

    #[test]
    fn stopping_keeps_what_there_is_and_gives_back_what_it_had_not_read() {
        let mut t = Test::ready();
        t.say("A story");
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        t.say("About a mouse");
        t.say("With a hat");
        let read = t.sent().0[1]["params"]["clientUserMessageId"].clone();
        t.tell("item/completed", json!({ "item": { "type": "userMessage", "id": "u", "clientId": read } }));
        t.tell("item/started", json!({ "item": { "type": "agentMessage", "id": "m" } }));
        t.tell("item/agentMessage/delta", json!({ "delta": "Once upon" }));
        t.sent();
        t.codex.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        assert_eq!(t.sent().1[0]["data"], json!({ "steering": [{ "text": "With a hat" }] }));
        t.tell("turn/completed", json!({ "turn": { "status": "interrupted" } }));
        assert_eq!(t.chat(), ["User About a mouse", "Agent Once upon"]);
    }

    #[test]
    fn the_user_decides() {
        let mut t = Test::ready();
        t.say("Go");
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        t.tell("item/started", json!({ "item": { "type": "fileChange", "id": "f", "changes": [{ "path": "a.txt", "kind": { "type": "update" }, "diff": "@@ -1 +1 @@\n-old\n+new" }] } }));
        t.sent();
        let mut ask = |id: u64, method: &str, params: Value, answer: Value| {
            t.agent(json!({ "id": id, "method": method, "params": params }));
            let asked = t.sent().1.remove(0);
            let mut reply = answer;
            (reply["type"], reply["id"]) = (json!("extension_ui_response"), asked["id"].clone());
            t.codex.asked(reply);
            let (agent, _) = t.sent();
            assert_eq!(agent[0]["id"], id);
            (asked, agent[0]["result"].clone())
        };
        let (asked, result) = ask(0, "item/commandExecution/requestApproval",
            json!({ "threadId": "own-1", "reason": "Needs the network", "commandActions": [{ "command": "curl x" }], "availableDecisions": ["accept", "cancel"] }), json!({ "decision": "allow" }));
        assert_eq!((text(&asked["summary"]), text(&asked["detail"]), text(&asked["session"]), result), ("Needs the network", "curl x", "", json!({ "decision": "accept" })));
        let (asked, result) = ask(1, "item/fileChange/requestApproval", json!({ "itemId": "f" }), json!({ "decision": "deny" }));
        assert_eq!((text(&asked["diff"]), result), ("a.txt\n-old\n+new", json!({ "decision": "decline" })));
        let wanted = json!({ "permissions": { "network": { "enabled": true }, "fileSystem": null } });
        assert_eq!(ask(2, "item/permissions/requestApproval", wanted.clone(), json!({ "decision": "session" })).1, json!({ "permissions": { "network": { "enabled": true } }, "scope": "session" }));
        assert_eq!(ask(3, "item/permissions/requestApproval", wanted, json!({ "decision": "deny" })).1, json!({ "permissions": {}, "scope": "turn" }));
        let (_, result) = ask(4, "item/tool/requestUserInput", json!({ "questions": [{ "id": "fruit", "question": "Which?", "options": [{ "label": "Pear", "description": "" }] }] }), json!({ "answers": ["Pear"] }));
        assert_eq!(result, json!({ "answers": { "fruit": { "answers": ["Pear"] } } }));
        // Tool servers: a form, a page, and using one of their tools.
        let form = json!({ "mode": "form", "serverName": "github", "message": "New issue", "requestedSchema": { "properties": { "title": { "type": "string" } } } });
        let (asked, result) = ask(7, "mcpServer/elicitation/request", form, json!({ "answers": ["Broken"] }));
        assert_eq!((text(&asked["method"]), result), ("questions", json!({ "action": "accept", "content": { "title": "Broken" }, "_meta": null })));
        let page = json!({ "mode": "url", "serverName": "drive", "message": "Sign in", "url": "https://a.b" });
        let (asked, result) = ask(8, "mcpServer/elicitation/request", page, json!({ "decision": "deny" }));
        assert_eq!((text(&asked["url"]), result), ("https://a.b", json!({ "action": "decline", "content": null, "_meta": null })));
        let tool = json!({ "mode": "form", "serverName": "github", "message": "Allow it?", "requestedSchema": { "properties": {} },
            "_meta": { "codex_approval_kind": "mcp_tool_call", "persist": ["session", "always"], "tool_params": { "title": "x" } } });
        let (asked, result) = ask(9, "mcpServer/elicitation/request", tool, json!({ "decision": "session" }));
        assert!(text(&asked["detail"]).contains("\"title\": \"x\"") && asked["session"] == "this tool");
        assert_eq!(result["_meta"], json!({ "persist": "session" }));
        let (asked, _) = ask(10, "item/commandExecution/requestApproval", json!({ "command": "curl", "networkApprovalContext": { "host": "a.b", "protocol": "https" } }), json!({ "decision": "deny" }));
        assert_eq!((text(&asked["summary"]), text(&asked["detail"])), ("Codex wants to reach a.b", "a.b"));
        let more = json!({ "command": "\"C:\\pwsh.exe\" -Command 'npm i'", "cwd": "C:\\Other", "commandActions": [{ "command": "npm" }], "additionalPermissions": { "network": { "enabled": true }, "fileSystem": { "write": ["C:\\x"] } } });
        assert_eq!(text(&ask(11, "item/commandExecution/requestApproval", more, json!({ "decision": "deny" })).0["detail"]), "npm i\n\nin C:\\Other\n\nand may:\nuse the internet\nchange C:\\x");
        // Answered some other way, or the turn is over.
        t.agent(json!({ "id": 5, "method": "item/fileChange/requestApproval", "params": { "itemId": "f" } }));
        t.tell("serverRequest/resolved", json!({ "requestId": 5 }));
        t.agent(json!({ "id": 6, "method": "item/fileChange/requestApproval", "params": { "itemId": "f" } }));
        t.tell("turn/completed", json!({ "turn": { "status": "completed" } }));
        assert_eq!(t.sent().1.iter().filter(|a| a["method"] == "cancel").count(), 2);
    }

    #[test]
    fn a_helper_still_gets_its_answer_when_the_turn_is_over() {
        let mut t = Test::ready();
        t.say("Go");
        t.tell("turn/started", json!({ "turn": { "id": "t1" } }));
        t.agent(json!({ "method": "thread/started", "params": { "thread": { "id": "kid", "parentThreadId": "own-1", "agentNickname": "Ada" } } }));
        t.agent(json!({ "method": "item/started", "params": { "threadId": "kid", "item": { "type": "fileChange", "id": "k", "changes": [{ "path": "b.txt", "kind": { "type": "add" }, "diff": "hi" }] } } }));
        t.agent(json!({ "id": 20, "method": "item/fileChange/requestApproval", "params": { "threadId": "kid", "itemId": "k" } }));
        t.codex.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        t.tell("turn/completed", json!({ "turn": { "status": "interrupted" } }));
        let (_, app) = t.sent();
        let asked = app.iter().find(|a| a["method"] == "approval").unwrap();
        assert_eq!((text(&asked["helper"]), text(&asked["diff"]), app.iter().any(|a| a["method"] == "cancel")), ("Ada", "b.txt\n+hi", false));
        t.codex.asked(json!({ "type": "extension_ui_response", "id": asked["id"], "decision": "allow" }));
        assert_eq!(t.sent().0[0]["result"]["decision"], "accept");
        // Its own turn is over: then nobody waits for the answer.
        t.agent(json!({ "id": 21, "method": "item/fileChange/requestApproval", "params": { "threadId": "kid", "itemId": "k" } }));
        t.agent(json!({ "method": "turn/completed", "params": { "threadId": "kid", "turn": {} } }));
        assert_eq!(t.sent().1.last().unwrap()["method"], "cancel");
    }

    #[test]
    fn goes_on_with_a_chat_of_before_and_says_what_went_wrong() {
        let mut t = Test::ready();
        t.codex.asked(json!({ "type": "set_session_name", "id": "n", "name": "Mine" }));
        let mut again = Codex::new(t.codex.setup.clone(), "key-1", "C:\\Game");
        assert_eq!((again.own.as_deref(), again.title.as_str()), (Some("own-1"), "Mine"));
        again.open_thread();
        t.codex = again;
        assert_eq!(text(&t.sent().0[0]["method"]), "thread/resume");
        t.codex.is_ready = true;
        t.codex.asked(json!({ "type": "set_model", "id": "m", "modelId": "luna" }));
        t.say("Hi");
        t.tell("turn/completed", json!({ "turn": { "status": "failed", "error": { "message": "You are out of credits" } } }));
        assert_eq!(text(&t.sent().1.last().unwrap()["last"]), "Codex stopped with an error: You are out of credits");
        t.say("Hi");
        t.tell("turn/completed", json!({ "turn": { "status": "failed", "error": { "message": "401", "codexErrorInfo": { "httpConnectionFailed": { "httpStatusCode": 401 } } } } }));
        assert!(t.sent().1.iter().any(|a| a["type"] == "notice" && a["message"] == not_logged_in("Codex").as_str()));
    }
}
