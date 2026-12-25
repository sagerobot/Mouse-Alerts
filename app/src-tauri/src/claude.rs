//! Claude Code without a terminal: `claude -p` with a line of JSON per message both ways, as Anthropic's Agent SDK runs
//! it. It is the user's own program, with their own login and settings. See `kinds.rs` for what this translates.
//!
//! It keeps the chat in its own file, which `transcript` reads, so this only tells what happens right now.

use std::collections::HashMap;

use protocol::form::Form;
use serde_json::{json, Value};

use crate::kinds::{not_logged_in, response, text, Line, Out, Setup, Translator, TOOLS};

pub fn args(setup: &Setup, key: &str, folder: &str) -> Vec<String> {
    let mut args: Vec<String> = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--permission-prompt-tool", "stdio", if setup.goes_on { "--resume" } else { "--session-id" }, key].map(String::from).into();
    if let Some((exe, tools)) = setup.tools(key, folder) {
        let mut servers = serde_json::Map::new();
        servers.insert(TOOLS.into(), json!({ "command": exe, "args": tools }));
        // They only do what the user sees, and ask themselves where that is needed.
        args.extend(["--mcp-config".into(), json!({ "mcpServers": servers }).to_string(), format!("--allowedTools=mcp__{TOOLS}")]);
    }
    if let Some(brief) = &setup.brief {
        args.extend(["--append-system-prompt-file".into(), brief.to_string_lossy().into_owned()]);
    }
    if !setup.rule.is_empty() {
        args.extend(["--append-system-prompt".into(), setup.rule.clone()]);
    }
    args
}

/// What an answer of it is to.
enum Call {
    Hello,
    Settings,
    Memory,
    /// The app stopped it, and wants to know what it hadn't read.
    Stop(Value),
    /// Something nobody waits for.
    Quiet,
    /// Something the app asked, with its id.
    App(Value),
}

/// An approval or question the user hasn't answered.
struct Open {
    id: String,
    /// What the tool was given.
    input: Value,
    /// What a yes for the whole session would change.
    session: Vec<Value>,
    /// A tool server asks this.
    form: Option<Form>,
    /// Someone waits for it who goes on when the turn is over, like a helper in the background.
    stays: bool,
}

pub struct Claude {
    setup: Setup,
    key: String,
    is_ready: bool,
    failed: Option<String>,
    /// What the app asked before it was ready.
    early: Vec<Value>,
    calls: HashMap<String, Call>,
    last: u64,
    working: bool,
    /// The user stopped it.
    stopping: bool,
    /// What the user wrote while it worked, by the id we gave it.
    waiting: Vec<(String, String)>,
    /// The last thing it said in this turn, for the alert.
    said: String,
    needs_login: bool,
    compacting: bool,
    /// What it started that goes on by itself; it wakes up when that is done.
    background: usize,
    open: Vec<Open>,
    models: Vec<Value>,
    commands: Vec<Value>,
    model: String,
    level: String,
    title: String,
    /// How full its memory is, in percent.
    full: f64,
    out: Out,
}

/// What `change` to the permissions means, or `None` for one we don't offer.
fn allows(change: &Value) -> Option<String> {
    match text(&change["type"]) {
        "addRules" if change["behavior"] == "allow" => {
            let rules = change["rules"].as_array()?.iter().map(|r| match r["ruleContent"].as_str() {
                Some(content) => format!("{} {content}", text(&r["toolName"])),
                None => text(&r["toolName"]).to_string(),
            });
            Some(rules.collect::<Vec<_>>().join(", "))
        }
        "addDirectories" => {
            Some(format!("working in {}", change["directories"].as_array()?.iter().map(text).collect::<Vec<_>>().join(", ")))
        }
        "setMode" if change["mode"] == "acceptEdits" => Some("changing files".into()),
        _ => None,
    }
}

impl Claude {
    pub fn new(setup: Setup, key: &str) -> Self {
        Self {
            title: setup.title.clone(), setup, key: key.into(), is_ready: false, failed: None, early: Vec::new(), calls: HashMap::new(), last: 0,
            working: false, stopping: false, waiting: Vec::new(), said: String::new(), needs_login: false, compacting: false, background: 0, open: Vec::new(), models: Vec::new(),
            commands: Vec::new(), model: String::new(), level: String::new(), full: 0.0, out: Out::default(),
        }
    }

    fn request(&mut self, request: Value, call: Call) {
        self.last += 1;
        let id = format!("app-{}", self.last);
        self.out.agent(json!({ "type": "control_request", "request_id": id, "request": request }));
        self.calls.insert(id, call);
    }

    /// Ask what it runs in, and how full its memory is.
    fn look(&mut self) {
        self.request(json!({ "subtype": "get_settings" }), Call::Settings);
        self.request(json!({ "subtype": "get_context_usage" }), Call::Memory);
    }

    fn answered(&mut self, response: &Value) {
        let Some(call) = self.calls.remove(text(&response["request_id"])) else { return };
        let data = &response["response"];
        let failed = (response["subtype"] != "success").then(|| response["error"].as_str().unwrap_or("Claude Code refused that.").to_string());
        match call {
            Call::Hello => {
                self.failed = failed;
                self.is_ready = true;
                if self.failed.is_none() {
                    self.models = data["models"].as_array().cloned().unwrap_or_default();
                    self.commands = data["commands"].as_array().into_iter().flatten().map(|c| json!({
                        "name": c["name"], "description": c["description"], "aliases": c["aliases"],
                        "input": c["argumentHint"].as_str().filter(|h| !h.is_empty()).map(|hint| json!({ "hint": hint })),
                    })).collect();
                    self.look();
                    if let Some(opener) = self.setup.opener.take() {
                        self.send(json!(opener), true);
                    }
                }
                for asked in std::mem::take(&mut self.early) {
                    self.asked(asked);
                }
            }
            Call::Settings if failed.is_none() => {
                self.model = text(&data["applied"]["model"]).into();
                self.level = text(&data["applied"]["effort"]).into();
                self.out.tell(json!({ "type": "config_update" }));
            }
            Call::Memory if failed.is_none() => {
                self.full = data["percentage"].as_f64().unwrap_or(self.full);
                self.out.tell(json!({ "type": "config_update" }));
            }
            Call::Settings | Call::Memory | Call::Quiet => {}
            Call::Stop(id) => {
                let back = data["cancelled"].as_array().into_iter().flatten();
                let texts: Vec<Value> = back.filter_map(|uuid| self.waiting.iter().find(|(w, _)| uuid == w.as_str()))
                    .map(|(_, text)| json!({ "text": text })).collect();
                self.out.respond(&id, failed.map_or(Ok(json!({ "steering": texts })), Err));
            }
            Call::App(id) => {
                self.out.respond(&id, failed.map_or(Ok(json!({})), Err));
                self.look();
            }
        }
    }

    // ---- what it says ----

    fn works(&mut self) {
        if !self.working {
            self.working = true;
            self.said.clear();
            self.out.tell(json!({ "type": "agent_start" }));
        }
    }

    fn system(&mut self, frame: &Value) {
        match text(&frame["subtype"]) {
            "init" => self.works(), // also when something in the background woke it up
            "background_tasks_changed" => self.background = frame["tasks"].as_array().map_or(0, Vec::len),
            "status" => {
                let compacting = frame["status"] == "compacting";
                if compacting != self.compacting {
                    self.compacting = compacting;
                    let kind = if compacting { "auto_compaction_start" } else { "auto_compaction_end" };
                    self.out.tell(json!({ "type": kind }));
                }
            }
            _ => {}
        }
    }

    fn stream(&mut self, event: &Value) {
        let say = |what: Value| json!({ "type": "message_update", "assistantMessageEvent": what });
        let (block, delta) = (&event["content_block"], &event["delta"]);
        let told = match (text(&event["type"]), text(&block["type"]), text(&delta["type"])) {
            ("message_start", ..) => json!({ "type": "message_start", "message": { "role": "assistant" } }),
            ("message_stop", ..) => json!({ "type": "message_end", "message": { "role": "assistant" } }),
            ("content_block_start", "text", _) => say(json!({ "type": "text_start" })),
            ("content_block_start", "thinking", _) => say(json!({ "type": "thinking_start" })),
            ("content_block_start", "tool_use", _) => json!({ "type": "tool_execution_start" }),
            ("content_block_delta", _, "text_delta") => say(json!({ "type": "text_delta", "delta": delta["text"] })),
            ("content_block_delta", _, "thinking_delta") => say(json!({ "type": "thinking_delta", "delta": delta["thinking"] })),
            _ => return,
        };
        self.out.tell(told);
    }

    fn ended(&mut self, result: &Value) {
        if !self.working {
            return;
        }
        let aborted = std::mem::take(&mut self.stopping) || text(&result["terminal_reason"]).starts_with("aborted");
        let words = text(&result["result"]).trim();
        if result["is_error"] == true && !aborted {
            let why = result["errors"][0].as_str().filter(|_| words.is_empty()).unwrap_or(words);
            let needs_login = std::mem::take(&mut self.needs_login) || ["Not logged in", "Failed to authenticate"].iter().any(|start| why.starts_with(start));
            self.said = if needs_login { not_logged_in("Claude Code") } else { format!("Claude Code stopped with an error: {why}") };
            self.out.tell(json!({ "type": "notice", "level": "error", "message": self.said }));
        } else if self.said.is_empty() && !words.is_empty() && !aborted {
            self.out.tell(json!({ "type": "notice", "message": words })); // what a command of its own put out
        }
        self.working = false;
        self.drop_open(|o| !o.stays);
        self.out.tell(json!({ "type": "agent_end", "isTerminal": true, "last": self.said, "aborted": aborted, "background": self.background > 0 }));
        self.look();
    }

    fn permission(&mut self, id: &str, asked: &Value) {
        let (tool, input) = (text(&asked["tool_name"]), &asked["input"]);
        let helper = asked["agent_id"].as_str().map(|agent| {
            let file = crate::chat::homes().and_then(|h| h.find(&self.key));
            file.and_then(|(_, f)| server::transcript::helper_name(&f, agent)).unwrap_or_else(|| "Helper".into())
        });
        let mut open = Open { id: id.into(), input: input.clone(), session: Vec::new(), form: None, stays: helper.is_some() || asked["non_blocking"] == true };
        if tool == "AskUserQuestion" {
            let questions: Vec<Value> = input["questions"].as_array().into_iter().flatten().map(|q| json!({
                "question": q["question"], "multi_select": q["multiSelect"] == true,
                "options": q["options"].as_array().into_iter().flatten()
                    .map(|o| json!({ "label": o["label"], "description": o["description"].as_str().unwrap_or_default() })).collect::<Vec<_>>(),
            })).collect();
            self.out.dialog(json!({ "id": id, "method": "questions", "questions": questions, "helper": helper }));
            self.open.push(open);
            return;
        }
        let offered = asked["permission_suggestions"].as_array().into_iter().flatten().filter_map(|s| Some((s, allows(s)?)));
        let (changes, means): (Vec<Value>, Vec<String>) = offered.map(|(s, means)| {
            let mut change = s.clone();
            change["destination"] = json!("session"); // never for good: that would end up in the user's settings
            (change, means)
        }).unzip();
        open.session = changes;
        let detail = ["command", "file_path", "notebook_path", "path", "url", "plan"].iter().find_map(|k| input[*k].as_str()).map_or_else(|| format!("{input:#}"), String::from);
        let summary = match (tool, input["description"].as_str()) {
            ("ExitPlanMode", _) => "Claude Code wants to start on this plan".into(),
            (_, Some(about)) if !about.is_empty() => about.to_string(),
            ("Edit" | "NotebookEdit", _) => "Claude Code wants to change a file".into(),
            ("Write", _) => "Claude Code wants to write a file".into(),
            ("WebFetch", _) => "Claude Code wants to open a web page".into(),
            _ => format!("Claude Code wants to use {}", tool.trim_start_matches("mcp__").replace("__", ": ").replace('_', " ")),
        };
        self.out.dialog(json!({ "id": id, "method": "approval", "tool": tool, "summary": summary, "detail": detail, "session": means.join("; "), "helper": helper,
            "diff": protocol::change::claude(tool, input), "plan": tool == "ExitPlanMode" }));
        self.open.push(open);
    }

    /// These are out of date: take them off the screen.
    fn drop_open(&mut self, which: impl Fn(&Open) -> bool) {
        let (gone, open): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open).into_iter().partition(|o| which(o));
        self.open = open;
        for open in gone {
            self.out.withdraw(&open.id);
        }
    }

    /// A tool server wants something from the user.
    fn form(&mut self, id: &str, asked: &Value) {
        let form = Form {
            server: asked["display_name"].as_str().unwrap_or(text(&asked["mcp_server_name"])).into(), message: text(&asked["message"]).into(),
            url: asked["url"].as_str().map(String::from), schema: asked["requested_schema"].clone(),
            order: asked["property_order"].as_array().into_iter().flatten().map(|n| text(n).to_string()).collect(),
        };
        self.out.form(id, &form, None);
        self.open.push(Open { id: id.into(), input: Value::Null, session: Vec::new(), form: Some(form), stays: false });
    }

    // ---- what the app asks ----

    fn send(&mut self, content: Value, is_ours: bool) {
        let mut frame = json!({ "type": "user", "message": { "role": "user", "content": &content } });
        if is_ours {
            frame["isSynthetic"] = json!(true); // it isn't shown as something the user said
        }
        if self.working {
            let uuid = uuid::Uuid::new_v4().to_string();
            frame["uuid"] = json!(uuid);
            let text = content.as_str().or(content[0]["text"].as_str()).unwrap_or_default();
            self.waiting.push((uuid, text.into()));
        } else {
            self.waiting.clear();
        }
        self.works();
        self.out.agent(frame);
    }

    /// The row of the model it runs in.
    fn row(&self) -> Option<&Value> {
        let runs = |m: &&Value| m["resolvedModel"] == self.model.as_str() || m["value"] == self.model.as_str();
        self.models.iter().filter(|m| m["value"] != "default").find(runs).or_else(|| self.models.iter().find(runs))
    }

    fn state(&self) -> Value {
        let row = self.row();
        json!({
            "sessionId": self.key, "sessionName": self.title, "isStreaming": self.working, "isCompacting": self.compacting,
            "contextUsage": { "percent": self.full }, "configuredThinkingLevel": self.level,
            "model": { "provider": "Claude Code", "id": self.model, "name": row.map(|m| m["displayName"].clone()) },
            "thinkingLevels": row.map(|m| m["supportedEffortLevels"].clone()),
        })
    }

    fn reply(&mut self, frame: &Value) {
        let Some(at) = self.open.iter().position(|o| frame["id"] == o.id.as_str()) else { return };
        let Open { id, mut input, session, form, .. } = self.open.remove(at);
        let decision = if let Some(form) = form {
            form.result(&response(frame))
        } else if let Some(answers) = frame["answers"].as_array() {
            let given: serde_json::Map<String, Value> = input["questions"].as_array().into_iter().flatten().zip(answers)
                .map(|(q, answer)| (text(&q["question"]).to_string(), answer.clone())).collect();
            input["answers"] = given.into();
            json!({ "behavior": "allow", "updatedInput": input })
        } else {
            match text(&frame["decision"]) {
                "session" => json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": session }),
                "allow" => json!({ "behavior": "allow", "updatedInput": input }),
                _ => json!({ "behavior": "deny", "message": "The user said no. Don't try to get there another way; ask how they want to go on." }),
            }
        };
        self.out.agent(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": decision } }));
    }
}

impl Translator for Claude {
    fn begin(&mut self) {
        self.request(json!({ "subtype": "initialize" }), Call::Hello);
    }

    fn heard(&mut self, frame: Value) {
        let is_main = frame["parent_tool_use_id"].is_null();
        match text(&frame["type"]) {
            "control_response" => self.answered(&frame["response"]),
            "control_request" => {
                let id = text(&frame["request_id"]);
                match text(&frame["request"]["subtype"]) {
                    "can_use_tool" => self.permission(id, &frame["request"]),
                    "elicitation" => self.form(id, &frame["request"]),
                    _ => self.out.agent(json!({ "type": "control_response", "response": { "subtype": "error", "request_id": id, "error": "not supported" } })),
                }
            }
            "control_cancel_request" => {
                let id = text(&frame["request_id"]);
                if let Some(at) = self.open.iter().position(|o| o.id == id) {
                    self.open.remove(at);
                    self.out.withdraw(id);
                }
            }
            "system" => self.system(&frame),
            "stream_event" if is_main => self.stream(&frame["event"]),
            "assistant" if is_main => {
                self.needs_login = frame["error"] == "authentication_failed";
                let parts = frame["message"]["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str());
                let words = parts.collect::<Vec<_>>().join("\n\n");
                if !words.trim().is_empty() {
                    self.said = words;
                }
            }
            "result" => self.ended(&frame),
            _ => {}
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
        match text(&frame["type"]) {
            "get_state" => self.out.respond(id, Ok(self.state())),
            "get_available_commands" => self.out.respond(id, Ok(json!({ "commands": self.commands }))),
            "prompt" => {
                let images = frame["images"].as_array().into_iter().flatten()
                    .map(|i| json!({ "type": "image", "source": { "type": "base64", "media_type": i["mimeType"], "data": i["data"] } }));
                let words = Some(&frame["message"]).filter(|m| **m != "").map(|m| json!({ "type": "text", "text": m }));
                let parts: Vec<Value> = words.into_iter().chain(images).collect();
                // One of its commands has to be plain text.
                self.send(if parts.len() == 1 && parts[0]["type"] == "text" { frame["message"].clone() } else { json!(parts) }, false);
                self.out.respond(id, Ok(json!({})));
            }
            "set_session_name" => {
                self.title = text(&frame["name"]).into();
                self.request(json!({ "subtype": "rename_session", "title": self.title }), Call::Quiet);
                self.out.respond(id, Ok(json!({})));
            }
            "abort_and_restore_queue" => {
                self.stopping = self.working;
                self.drop_open(|o| !o.stays);
                self.request(json!({ "subtype": "interrupt", "cancel_queued": true }), Call::Stop(id.clone()));
            }
            "get_model_picker" => {
                let current = self.row().map(|m| m["value"].clone());
                let rows: Vec<Value> = self.models.iter().map(|m| json!({
                    "provider": "Claude Code", "id": m["value"], "name": m["displayName"], "current": current.as_ref() == Some(&m["value"]),
                })).collect();
                self.out.respond(id, Ok(json!({ "rows": rows })));
            }
            "set_model" => self.request(json!({ "subtype": "set_model", "model": frame["modelId"] }), Call::App(id.clone())),
            "set_thinking_level" => {
                self.request(json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": frame["level"] } }), Call::App(id.clone()));
            }
            // On a copy of the chat that nobody sees; it reads the cache, which starts its time over.
            "keep_warm" => {
                let question = "This only keeps the cache warm. Reply with just: ok";
                self.request(json!({ "subtype": "side_question", "question": question }), Call::App(id.clone()));
            }
            "extension_ui_response" => self.reply(&frame),
            "set_event_filter" => {}
            other => self.out.respond(id, Err(format!("Claude Code can't do that ({other})."))),
        }
    }

    fn out(&mut self) -> Vec<Line> {
        std::mem::take(&mut self.out.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One that has started.
    fn ready() -> Claude {
        let mut c = Claude::new(Setup { kind: "claude".into(), ..Default::default() }, "key-1");
        c.begin();
        c.heard(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "app-1", "response": {
            "models": [
                { "value": "default", "resolvedModel": "claude-opus", "displayName": "Default", "supportedEffortLevels": ["low"] },
                { "value": "opus", "resolvedModel": "claude-opus", "displayName": "Opus", "supportedEffortLevels": ["low", "high"] },
            ],
            "commands": [{ "name": "compact", "description": "Make room", "argumentHint": "<what>" }],
        } } }));
        c.heard(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "app-2", "response": { "applied": { "model": "claude-opus", "effort": "high" } } } }));
        sent(&mut c);
        c
    }

    /// What went to the agent, and to the app, since last time.
    fn sent(c: &mut Claude) -> (Vec<Value>, Vec<Value>) {
        let (mut agent, mut app) = (Vec::new(), Vec::new());
        for line in c.out() {
            match line {
                Line::Agent(l) => agent.push(serde_json::from_str(&l).unwrap()),
                Line::App(l) => app.push(serde_json::from_str(&l).unwrap()),
            }
        }
        (agent, app)
    }

    fn kinds(events: &[Value]) -> Vec<&str> {
        events.iter().map(|e| text(&e["type"])).collect()
    }

    fn say(c: &mut Claude, words: &str) {
        c.asked(json!({ "type": "prompt", "id": "p", "message": words }));
    }

    fn ask(tool: &str, input: Value, more: Value) -> Value {
        json!({ "type": "control_request", "request_id": "q1", "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input, "permission_suggestions": more } })
    }

    #[test]
    fn a_turn_is_told_as_omp_would() {
        let mut c = ready();
        say(&mut c, "Fix it");
        c.heard(json!({ "type": "system", "subtype": "init" }));
        for event in [json!({ "type": "message_start" }), json!({ "type": "content_block_start", "content_block": { "type": "text" } }),
            json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": "Done" } }), json!({ "type": "message_stop" })] {
            c.heard(json!({ "type": "stream_event", "event": event, "parent_tool_use_id": null }));
        }
        // What a helper says is not for the user.
        c.heard(json!({ "type": "stream_event", "event": { "type": "message_start" }, "parent_tool_use_id": "t" }));
        c.heard(json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Done" }] } }));
        c.heard(json!({ "type": "assistant", "parent_tool_use_id": "t", "message": { "content": [{ "type": "text", "text": "helper" }] } }));
        c.heard(json!({ "type": "result", "result": "Done" }));
        let (agent, app) = sent(&mut c);
        assert_eq!((text(&agent[0]["message"]["content"]), agent[0].get("isSynthetic")), ("Fix it", None));
        assert_eq!(kinds(&app), ["agent_start", "response", "message_start", "message_update", "message_update", "message_end", "agent_end"]);
        let end = app.last().unwrap();
        assert_eq!((text(&end["last"]), &end["aborted"], &end["background"]), ("Done", &json!(false), &json!(false)));
        c.asked(json!({ "type": "get_state", "id": "s" }));
        let state = &sent(&mut c).1[0]["data"];
        assert_eq!((text(&state["model"]["name"]), text(&state["configuredThinkingLevel"]), &state["thinkingLevels"], &state["isStreaming"]), ("Opus", "high", &json!(["low", "high"]), &json!(false)));
    }

    #[test]
    fn work_in_the_background_wakes_it_up_again() {
        let mut c = ready();
        say(&mut c, "Build it");
        c.heard(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": [{}] }));
        c.heard(json!({ "type": "result", "result": "" }));
        assert_eq!(sent(&mut c).1.last().unwrap()["background"], true);
        c.heard(json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": [] }));
        c.heard(json!({ "type": "system", "subtype": "init" }));
        c.heard(json!({ "type": "result", "result": "" }));
        let (_, app) = sent(&mut c);
        assert_eq!((kinds(&app), &app[1]["background"]), (vec!["agent_start", "agent_end"], &json!(false)));
    }

    #[test]
    fn the_user_decides() {
        let mut c = ready();
        say(&mut c, "Go");
        let more = json!([
            { "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "npm test:*" }], "destination": "localSettings" },
            { "type": "setMode", "mode": "bypassPermissions", "destination": "session" },
        ]);
        c.heard(ask("Bash", json!({ "command": "npm test", "description": "Run the tests" }), more));
        let (_, app) = sent(&mut c);
        let asked = app.last().unwrap();
        assert_eq!((text(&asked["tool"]), text(&asked["summary"]), text(&asked["detail"]), text(&asked["session"])), ("Bash", "Run the tests", "npm test", "Bash npm test:*"));
        c.asked(json!({ "type": "extension_ui_response", "id": "q1", "decision": "session" }));
        c.asked(json!({ "type": "extension_ui_response", "id": "q1", "decision": "deny" })); // too late
        let (agent, _) = sent(&mut c);
        let answer = &agent[0]["response"]["response"];
        assert_eq!((agent.len(), text(&answer["behavior"]), answer["updatedPermissions"].as_array().unwrap().len()), (1, "allow", 1));
        assert_eq!(answer["updatedPermissions"][0]["destination"], "session"); // not for good

        c.heard(ask("Write", json!({ "file_path": "a.txt", "content": "x" }), Value::Null));
        c.asked(json!({ "type": "extension_ui_response", "id": "q1", "decision": "deny" }));
        assert_eq!(sent(&mut c).0[0]["response"]["response"]["behavior"], "deny");

        // It thought better of it, or was stopped.
        c.heard(ask("Write", json!({ "file_path": "a.txt" }), Value::Null));
        c.heard(json!({ "type": "control_cancel_request", "request_id": "q1" }));
        c.heard(ask("Write", json!({ "file_path": "a.txt" }), Value::Null));
        c.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        c.heard(json!({ "type": "result", "is_error": true, "subtype": "error_during_execution", "errors": ["diagnostic"] }));
        let (_, app) = sent(&mut c);
        assert_eq!(app.iter().filter(|a| a["method"] == "cancel").count(), 2);
        assert_eq!((&app.last().unwrap()["aborted"], app.iter().any(|a| a["type"] == "notice")), (&json!(true), false));
    }

    #[test]
    fn a_helper_still_gets_its_answer_when_the_turn_is_over() {
        let mut c = ready();
        say(&mut c, "Go");
        let mut asked = ask("Edit", json!({ "file_path": "a.txt", "old_string": "1", "new_string": "2" }), Value::Null);
        asked["request"]["agent_id"] = json!("ab1");
        c.heard(asked);
        c.heard(json!({ "type": "result", "result": "" }));
        c.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        let (_, app) = sent(&mut c);
        let dialog = app.iter().find(|a| a["method"] == "approval").unwrap();
        assert_eq!((text(&dialog["helper"]), text(&dialog["diff"]), app.iter().any(|a| a["method"] == "cancel")), ("Helper", "-1\n+2", false));
        c.asked(json!({ "type": "extension_ui_response", "id": "q1", "decision": "allow" }));
        assert_eq!(sent(&mut c).0[0]["response"]["response"]["behavior"], "allow");
    }

    #[test]
    fn what_a_tool_server_asks_reaches_the_user() {
        let mut c = ready();
        let form = json!({ "type": "control_request", "request_id": "e1", "request": { "subtype": "elicitation", "mcp_server_name": "github", "message": "New issue",
            "mode": "form", "requested_schema": { "properties": { "title": { "type": "string" } } } } });
        c.heard(form);
        let asked = &sent(&mut c).1[0];
        assert_eq!((text(&asked["method"]), text(&asked["summary"]), &asked["can_refuse"]), ("questions", "github asks", &json!(true)));
        c.asked(json!({ "type": "extension_ui_response", "id": "e1", "answers": ["Broken"] }));
        assert_eq!(sent(&mut c).0[0]["response"]["response"], json!({ "action": "accept", "content": { "title": "Broken" } }));
        c.heard(json!({ "type": "control_request", "request_id": "e2", "request": { "subtype": "elicitation", "mcp_server_name": "drive", "message": "Sign in", "mode": "url", "url": "https://a.b" } }));
        assert_eq!(sent(&mut c).1[0]["url"], "https://a.b");
        c.asked(json!({ "type": "extension_ui_response", "id": "e2", "decision": "deny" }));
        assert_eq!(sent(&mut c).0[0]["response"]["response"], json!({ "action": "decline" }));
    }

    #[test]
    fn stopping_gives_back_what_it_had_not_read() {
        let mut c = ready();
        say(&mut c, "Write a story");
        say(&mut c, "About a mouse");
        let uuid = sent(&mut c).0[1]["uuid"].clone();
        c.asked(json!({ "type": "abort_and_restore_queue", "id": "x" }));
        let request = sent(&mut c).0[0]["request_id"].clone();
        c.heard(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request, "response": { "cancelled": [uuid] } } }));
        assert_eq!(sent(&mut c).1[0]["data"], json!({ "steering": [{ "text": "About a mouse" }] }));
    }

    #[test]
    fn answers_go_back_with_their_questions() {
        let mut c = ready();
        say(&mut c, "Ask me");
        c.heard(ask("AskUserQuestion", json!({ "questions": [
            { "question": "Which fruit?", "options": [{ "label": "Apple", "description": "Red" }], "multiSelect": true }, { "question": "Why?", "options": [] },
        ] }), Value::Null));
        let (_, app) = sent(&mut c);
        let asked = app.last().unwrap();
        let questions: Vec<protocol::QuestionSpec> = serde_json::from_value(asked["questions"].clone()).unwrap();
        assert!(asked["method"] == "questions" && questions[0].multi_select && questions[0].options[0].description == "Red");
        c.asked(json!({ "type": "extension_ui_response", "id": "q1", "answers": ["Apple", "Sweet"] }));
        let input = &sent(&mut c).0[0]["response"]["response"]["updatedInput"];
        assert_eq!((input["answers"].clone(), input["questions"].as_array().unwrap().len()), (json!({ "Which fruit?": "Apple", "Why?": "Sweet" }), 2));
    }

    #[test]
    fn says_what_went_wrong_and_what_a_command_put_out() {
        let mut c = ready();
        say(&mut c, "/usage");
        c.heard(json!({ "type": "result", "result": "You used 10%" }));
        let (_, app) = sent(&mut c);
        assert!(app.iter().any(|a| a["type"] == "notice" && a["message"] == "You used 10%"));
        say(&mut c, "Hi");
        c.heard(json!({ "type": "result", "is_error": true, "result": "Not logged in" }));
        assert_eq!(text(&sent(&mut c).1.last().unwrap()["last"]), not_logged_in("Claude Code"));
        say(&mut c, "Hi");
        c.heard(json!({ "type": "result", "is_error": true, "result": "Overloaded" }));
        assert_eq!(text(&sent(&mut c).1.last().unwrap()["last"]), "Claude Code stopped with an error: Overloaded");
        let mut c = Claude::new(Setup::default(), "key-1");
        c.begin();
        c.asked(json!({ "type": "get_state", "id": "a" }));
        c.heard(json!({ "type": "control_response", "response": { "subtype": "error", "request_id": "app-1", "error": "too old" } }));
        assert_eq!(text(&sent(&mut c).1[0]["error"]), "too old");
    }

    #[test]
    fn starts_a_new_chat_or_goes_on_with_one() {
        let new = Setup { kind: "claude".into(), rule: "Be short".into(), ..Default::default() };
        let line = args(&new, "k", "C:\\Game").join(" ");
        assert!(line.contains("--session-id k") && line.contains("--allowedTools=mcp__mouse_alerts") && line.ends_with("--append-system-prompt Be short"));
        let old = Setup { goes_on: true, brief: Some("b.md".into()), ..new };
        let line = args(&old, "k", "C:\\Game").join(" ");
        assert!(line.contains("--resume k") && line.contains("--append-system-prompt-file b.md") && !line.contains("--session-id"));
    }
}
