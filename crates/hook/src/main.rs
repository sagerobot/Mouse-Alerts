use protocol::{
    read_frame, write_frame, AgentStatus, Decision, JobAsk, ModMessage, ReplyAnswer, QuestionOption, QuestionSpec, Request, RequestKind,
    Response, Told, Turn, PIPE_NAME,
};
use protocol::form::Form;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{Read, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Provider { Claude, Codex }

fn provider_from_args(args: impl Iterator<Item = String>) -> Provider {
    let mut args = args.skip(1);
    while let Some(arg) = args.next() {
        if arg == "--provider" && args.next().as_deref() == Some("codex") {
            return Provider::Codex;
        }
    }
    Provider::Claude
}

fn basename(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// Walk up from `cwd`; the project root is the nearest ancestor for which
/// `has_git` is true. Returns `(project_name, project_dir)` — the root's
/// basename and full path. Falls back to `(basename(cwd), cwd)` when no
/// ancestor qualifies. Pure: the filesystem check is injected as `has_git`.
fn resolve_project_with(cwd: &str, has_git: impl Fn(&std::path::Path) -> bool) -> (String, String) {
    for anc in std::path::Path::new(cwd).ancestors() {
        if anc.as_os_str().is_empty() {
            continue;
        }
        if has_git(anc) {
            let dir = anc.to_string_lossy().into_owned();
            return (basename(&dir), dir);
        }
    }
    (basename(cwd), cwd.to_string())
}

/// Real wrapper: an ancestor qualifies iff it contains a `.git` entry
/// (file or directory — a file covers git worktrees/submodules).
fn resolve_project(cwd: &str) -> (String, String) {
    resolve_project_with(cwd, |p| p.join(".git").exists())
}

/// A tool of a connected server, as `github: create issue`.
fn server_tool(tool: &str) -> Option<String> {
    Some(tool.strip_prefix("mcp__")?.replace("__", ": ").replace('_', " "))
}

/// What the sub-agent that raised `v` is called; empty for the main one.
fn helper_of(v: &Value) -> String {
    let Some(id) = v["agent_id"].as_str().filter(|id| !id.is_empty()) else { return String::new() };
    v["transcript_path"].as_str().and_then(|file| transcript::helper_name(file.as_ref(), id))
        .unwrap_or_else(|| v["agent_type"].as_str().unwrap_or("Helper").to_string())
}

/// `req` with where `v` comes from.
fn about(v: &Value, req: Request) -> Request {
    let (project, project_dir) = resolve_project(v["cwd"].as_str().unwrap_or(""));
    Request {
        project, project_dir, session_id: v["session_id"].as_str().unwrap_or("").to_string(),
        agent_id: v["agent_id"].as_str().unwrap_or("").to_string(), helper: helper_of(v), ..req
    }
}

fn parse_hook_input(v: &Value) -> Request {
    let tool = v["tool_name"].as_str().unwrap_or("").to_string();
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let input = &v["tool_input"];

    let (kind, summary, detail, questions) = if tool == "AskUserQuestion" {
        let all = input["questions"].as_array().map(Vec::as_slice).unwrap_or_default();
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let questions: Vec<QuestionSpec> = all.iter().map(|q| QuestionSpec {
            question: text(&q["question"]),
            options: q["options"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
                .map(|o| QuestionOption { label: text(&o["label"]), description: text(&o["description"]) })
                .collect(),
            multi_select: q["multiSelect"].as_bool().unwrap_or(false),
            ..Default::default()
        }).collect();
        (RequestKind::Question, "Claude has a question for you".to_string(), String::new(), questions)
    } else if tool == PLAN {
        (RequestKind::Approval, "Claude Code wants to start on this plan".into(), input["plan"].as_str().unwrap_or("").into(), Vec::new())
    } else {
        // detail: prefer command, then file_path/path/url, else compact JSON of the input.
        let detail = input["command"].as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["notebook_path"].as_str())
            .or_else(|| input["path"].as_str())
            .or_else(|| input["url"].as_str())
            .or_else(|| input["query"].as_str().filter(|_| tool == "WebSearch"))
            .map(String::from)
            .unwrap_or_else(|| if input.as_object().is_none_or(|i| i.is_empty()) { String::new() } else { format!("{input:#}") });
        let summary = match server_tool(&tool) {
            Some(of) => format!("Use {of}"),
            None if tool == "WebSearch" => "Search the web".into(),
            None => input["description"].as_str().unwrap_or("").to_string(),
        };
        (RequestKind::Approval, summary, detail, Vec::new())
    };

    let (project, project_dir) = resolve_project(&cwd);
    Request {
        diff: protocol::change::claude(&tool, input),
        plan: tool == PLAN && !detail.is_empty(),
        kind, project, project_dir, tool, summary, detail, questions,
        session_id: v["session_id"].as_str().unwrap_or("").to_string(),
        agent_id: v["agent_id"].as_str().unwrap_or("").to_string(),
        helper: helper_of(v),
        ..Default::default()
    }
}

/// The tool with which Claude Code asks whether it may start on its plan.
const PLAN: &str = "ExitPlanMode";
const QUESTION: &str = "AskUserQuestion";

/// A tool server asks the user something: the form for it.
fn form_of(v: &Value) -> Form {
    let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
    Form { server: text("mcp_server_name"), message: text("message"), url: v["url"].as_str().map(String::from), schema: v["requested_schema"].clone(), ..Default::default() }
}

/// The user's answer to that; nothing if they'd rather answer in the terminal.
fn form_to_output(form: &Form, resp: &Response) -> Option<Value> {
    if resp.decision == Decision::Ask {
        return None;
    }
    let mut output = form.result(resp);
    output["hookEventName"] = json!("Elicitation");
    Some(json!({ "hookSpecificOutput": output }))
}

/// Open a web page the user agreed to.
fn open_page(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}

/// Map the user's box decision to the `PermissionRequest` hook's stdout JSON.
///
/// `PermissionRequest` only understands `allow`/`deny`; to defer to Claude Code's normal
/// interactive prompt the hook must write NOTHING and exit 0 (there is no `ask` behavior).
/// So Ask returns `None` and `main` prints nothing.
///
/// An answered question is an `allow` whose `updatedInput` is the tool's own `input` plus `answers`,
/// by question text: Claude Code then doesn't ask it again in the terminal. A plan needs its `input` back too.
/// `suggested` is what Claude Code would allow for a yes that covers the session.
fn response_to_output(resp: &Response, tool: &str, input: &Value, suggested: &Value) -> Option<Value> {
    let behavior = match resp.decision {
        Decision::Allow => "allow",
        Decision::Deny => "deny",
        Decision::Ask => return None, // fall through to the terminal prompt
    };
    let mut decision = json!({ "behavior": behavior });
    if resp.decision == Decision::Deny {
        if let Some(reason) = resp.reason() {
            decision["message"] = json!(protocol::said_no(reason));
        }
    } else if tool == QUESTION && !resp.answers.is_empty() {
        let mut updated = input.clone();
        updated["answers"] = input["questions"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
            .zip(&resp.answers)
            .map(|(q, answer)| (q["question"].as_str().unwrap_or("").to_string(), json!(answer)))
            .collect();
        decision["updatedInput"] = updated;
    } else {
        if tool == PLAN {
            decision["updatedInput"] = input.clone();
        }
        if resp.is_for_session() {
            decision["updatedPermissions"] = json!(protocol::permission::for_session(suggested).0);
        }
    }
    Some(json!({
        "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision }
    }))
}

/// Connect to the daemon. With several agents running, two hooks can arrive in the instant before
/// the daemon has put up its next pipe instance; that "busy" is worth waiting out, or the alert is
/// lost. Any other error (e.g. the daemon isn't running) fails at once.
fn open_pipe() -> std::io::Result<std::fs::File> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let mut tries = 0;
    loop {
        match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && tries < 60 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// Talk to the daemon. Any failure returns Ask (fail-safe).
fn ask_daemon(req: &Request) -> Response {
    open_pipe()
        .and_then(|mut pipe| {
            write_frame(&mut pipe, req)?;
            read_frame(&mut pipe)
        })
        .unwrap_or_else(|_| Decision::Ask.into())
}

fn converse<T: serde::de::DeserializeOwned>(message: &ModMessage) -> std::io::Result<T> {
    let mut pipe = open_pipe()?;
    write_frame(&mut pipe, message)?;
    read_frame(&mut pipe)
}

/// How long a command may be held right here. Both programs give a hook 10 minutes, and Codex runs the command after that.
const HOLD_SECS: u64 = 540;

/// Before a command: wait for its turn. Prints nothing when it may just run, also when nobody answers.
fn before_command(v: &Value) -> Option<Value> {
    let turn: Turn = converse(&ModMessage::Job(JobAsk {
        session_id: v["session_id"].as_str().unwrap_or_default().into(),
        project: resolve_project(v["cwd"].as_str().unwrap_or_default()).0,
        pid: foreground::agent_process().unwrap_or(0),
        command: v["tool_input"]["command"].as_str()?.into(),
        wait_secs: HOLD_SECS,
    })).ok()?;
    turn_to_output(&turn)
}

fn turn_to_output(turn: &Turn) -> Option<Value> {
    let mut output = json!({ "hookEventName": "PreToolUse" });
    if !turn.go {
        output["permissionDecision"] = json!("deny");
        output["permissionDecisionReason"] = json!(turn.say);
    } else if !turn.say.is_empty() {
        output["additionalContext"] = json!(turn.say);
    } else {
        return None;
    }
    Some(json!({ "hookSpecificOutput": output }))
}

/// Run by an agent whose command was refused: ends when it is its turn.
fn await_turn(id: u64) {
    match converse::<Turn>(&ModMessage::AwaitTurn { id }) {
        Ok(turn) => println!("{}", turn.say),
        Err(_) => println!("Mouse Alerts isn't running anymore. Run your command."),
    }
}

/// Run by the agent that leads a project: puts its waiting jobs in the order of `ids`, or lists them without any.
fn order(ids: impl Iterator<Item = String>) {
    let ids = ids.filter_map(|id| id.trim_matches(',').parse().ok()).collect();
    match converse::<Told>(&ModMessage::Order { pids: foreground::processes_above(), ids }) {
        Ok(Told { error: Some(error), .. }) => println!("Not changed: {error}"),
        Ok(told) => println!("{}", told.text),
        Err(_) => println!("Mouse Alerts isn't running."),
    }
}

/// Fire-and-forget: hand a request to the daemon and return WITHOUT waiting for a response.
/// Used for Stop notifications — the Stop hook must not block Claude from ending its turn,
/// so we just push the alert and exit. `write_frame` flushes before the pipe is dropped.
fn notify_daemon(req: &impl serde::Serialize) {
    if let Ok(mut pipe) = open_pipe() {
        let _ = write_frame(&mut pipe, req);
    }
}

/// Tell the dock what our Claude Code mod says the session is doing: a state and the working folder.
fn report_status(session_id: String, mut rest: impl Iterator<Item = String>) {
    let Some(Ok(state)) = rest.next().map(|s| serde_json::from_value(json!(s))) else { return };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let (project, project_dir) = resolve_project(&rest.next().unwrap_or_default());
    notify_daemon(&ModMessage::Status(AgentStatus {
        session_id, state, at, project, project_dir,
        title: String::new(),
        pid: foreground::parent_process().unwrap_or(0), // Claude Code runs us itself
    }));
}

/// Hold on until the user answers `session_id`'s alert, then print the answer for our Claude Code
/// mod. Any failure prints "no reply", which makes the mod stop asking.
fn await_reply(session_id: String) {
    let answer = open_pipe()
        .and_then(|mut pipe| {
            write_frame(&mut pipe, &ModMessage::AwaitReply { session_id })?;
            read_frame::<_, ReplyAnswer>(&mut pipe)
        })
        .unwrap_or_default();
    println!("{}", json!(answer));
}

/// Hold on until the user writes something to `session_id`, then print it for our Claude Code mod. The
/// daemon may not be running yet, or stop meanwhile.
/// `warms`: that mod can keep the cache warm.
fn listen(session_id: String, warms: bool) {
    const RETRY: std::time::Duration = std::time::Duration::from_secs(5);
    /// Then the mod starts us again; Claude Code allows a process 10 minutes, and a line may be held for 9.
    const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(30);
    let started = std::time::Instant::now();
    let mut answer = None;
    while answer.is_none() && started.elapsed() < GIVE_UP {
        answer = open_pipe().and_then(|mut pipe| {
            write_frame(&mut pipe, &ModMessage::Listen { session_id: session_id.clone(), warms })?;
            read_frame::<_, ReplyAnswer>(&mut pipe)
        }).ok();
        if answer.is_none() {
            std::thread::sleep(RETRY);
        }
    }
    println!("{}", json!(answer.unwrap_or(ReplyAnswer { again: true, ..Default::default() })));
}

/// Whether a reply typed in the box can reach this session: our mod announces itself with this
/// variable (`2` if it takes pictures too).
fn can_reply(mod_flag: Option<&str>) -> bool {
    matches!(mod_flag, Some("1" | "2"))
}

/// Append a one-line diagnostic to `%TEMP%\mouse-alerts-hook.log` (best-effort, never fails
/// the hook). Records tool/project/decision — NOT the full tool input — so it's safe to
/// leave on and useful for confirming the hook is firing.
fn log_invocation(note: &str) {
    let dir = std::env::var("TEMP")
        .or_else(|_| std::env::var("TMP"))
        .unwrap_or_else(|_| ".".to_string());
    let path = std::path::Path::new(&dir).join("mouse-alerts-hook.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{note}");
    }
}

/// Pull the text of the LAST assistant message out of a Claude Code transcript (JSONL: one
/// event per line). Each assistant event looks like
/// `{"type":"assistant","message":{"content":[{"type":"text","text":"..."}]}}`.
/// Concatenates all text blocks of that last assistant message. Pure → unit-tested.
fn extract_last_assistant_message(jsonl: &str) -> Option<String> {
    let mut last: Option<String> = None;
    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"].as_str() != Some("assistant") {
            continue;
        }
        if let Some(content) = v["message"]["content"].as_array() {
            let text: String = content
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            if !text.is_empty() {
                last = Some(text);
            }
        }
    }
    last
}

/// Why Claude stopped, from a `StopFailure` payload. Its "last message" is what the terminal shows of the error.
fn failure(v: &Value) -> String {
    let why = ["last_assistant_message", "error_details", "error"].iter().find_map(|k| v[*k].as_str().filter(|w| !w.trim().is_empty()));
    format!("Claude Code stopped with an error: {}", why.unwrap_or("unknown"))
}

/// Best-effort: read Claude's last message for the Stop payload — prefer the inline
/// `last_assistant_message` field, else parse the pre-read transcript contents.
fn read_last_message(v: &Value, transcript: Option<&str>) -> String {
    if let Some(s) = v["last_assistant_message"].as_str() {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if let Some(contents) = transcript {
        if let Some(msg) = extract_last_assistant_message(contents) {
            return msg;
        }
    }
    String::new()
}

/// True iff the Stop payload carries a non-empty `background_tasks` array (Claude ended its
/// turn only to wait on background work). Absent / null / empty / non-array → false. Pure.
fn has_background_tasks(v: &Value) -> bool {
    v["background_tasks"].as_array().map_or(false, |a| !a.is_empty())
}

/// A script runs it (`codex exec`, `claude -p`): it ends with its first turn, so nothing waits for the user.
/// `codex exec --ephemeral` keeps no transcript, and says so in `v`; nothing else in Codex can do that.
fn is_one_shot(v: &Value, provider: Provider, transcript: Option<&str>, entrypoint: Option<&str>) -> bool {
    let is_exec = || {
        let first: Value = transcript?.lines().next().and_then(|line| serde_json::from_str(line).ok())?;
        Some(first["type"] == "session_meta" && first["payload"]["source"] == "exec")
    };
    entrypoint == Some("sdk-cli") || provider == Provider::Codex && v["transcript_path"].is_null() || is_exec().unwrap_or(false)
}

/// Build the provider-specific fire-and-forget waiting alert from a Stop payload.
fn stop_notification(v: &Value, provider: Provider, transcript: Option<&str>) -> Request {
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let (project, project_dir) = resolve_project(&cwd);
    Request {
        kind: RequestKind::Notification,
        project,
        project_dir,
        tool: String::new(),
        summary: match provider {
            Provider::Claude => "Claude is waiting for you",
            Provider::Codex => "Codex is waiting for you",
        }.to_string(),
        detail: String::new(),
        last_message: read_last_message(v, transcript),
        has_background_tasks: has_background_tasks(v),
        session_id: v["session_id"].as_str().unwrap_or("").to_string(),
        agent_id: v["agent_id"].as_str().unwrap_or("").to_string(),
        ..Default::default()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("--guessed"), Some(session_id)) => {
            return notify_daemon(&ModMessage::Guessed { session_id, text: args.next().unwrap_or_default() });
        }
        (Some("--status"), Some(session_id)) => return report_status(session_id, args),
        (Some("--turn"), Some(id)) => return await_turn(id.parse().unwrap_or(0)),
        (Some("--order"), first) => return order(first.into_iter().chain(args)),
        (Some("--await-reply"), Some(session)) => return await_reply(session),
        (Some("--listen"), Some(session)) => return listen(session, args.next().as_deref() == Some("warms")),
        (Some("--warmed"), Some(session_id)) => {
            let mut number = || args.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let (read, written) = (number(), number());
            return notify_daemon(&ModMessage::Warmed { session_id, read, written, error: args.next().filter(|e| !e.is_empty()) });
        }
        (Some("--prompted"), Some(session_id)) => {
            return notify_daemon(&ModMessage::Prompted { session_id });
        }
        _ => {}
    }

    let provider = provider_from_args(std::env::args());
    // Set by our OMP extension, which reports for that session itself. Without a session id this is
    // a hand-made bridge from before the extension existed, calling about the same thing.
    let omp_reports = std::env::var_os("MOUSE_ALERTS_OMP").is_some();
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return; // can't read input → emit nothing (defer / no-op), exit 0
    }
    let v: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return, // not JSON → no-op, exit 0
    };
    if omp_reports && v["session_id"].is_null() {
        return;
    }

    // The app runs this chat itself and is asked there. Not one that this chat starts: that has its own id.
    // Codex has an id of its own for the chat.
    let is_hosted = std::env::var("MOUSE_ALERTS_HOSTED").is_ok_and(|session| provider == Provider::Codex || v["session_id"] == session.as_str());
    if is_hosted && matches!(v["hook_event_name"].as_str(), Some("Stop" | "StopFailure" | "PermissionRequest" | "Elicitation")) {
        return;
    }

    // Stop: Claude finished a turn. Fire a non-blocking alert and exit WITHOUT any stdout —
    // a Stop hook that writes decision JSON could prevent Claude from stopping.
    if matches!(v["hook_event_name"].as_str(), Some("Stop" | "StopFailure")) {
        let transcript = v["transcript_path"].as_str().and_then(|p| std::fs::read_to_string(p).ok());
        let mut req = stop_notification(&v, provider, transcript.as_deref());
        if v["hook_event_name"] == "StopFailure" {
            if !req.agent_id.is_empty() {
                return; // its agent hears of that
            }
            req.last_message = failure(&v);
        }
        req.started_by = foreground::hook_started_by();
        if is_one_shot(&v, provider, transcript.as_deref(), std::env::var("CLAUDE_CODE_ENTRYPOINT").ok().as_deref()) {
            log_invocation(&format!("event=Stop project={} -> a script's, left alone", req.project));
            return;
        }
        let mod_flag = std::env::var("MOUSE_ALERTS_REPLY").ok();
        req.can_reply = !req.session_id.is_empty() && can_reply(mod_flag.as_deref());
        req.can_attach = req.can_reply && mod_flag.as_deref() == Some("2");
        log_invocation(&format!("event=Stop project={} -> notify", req.project));
        notify_daemon(&req);
        return;
    }

    match v["hook_event_name"].as_str() {
        Some("PreToolUse") => {
            if let Some(out) = before_command(&v) {
                println!("{out}");
            }
            return;
        }
        Some(event @ ("SessionStart" | "SubagentStart")) => {
            let told: Told = converse(&ModMessage::Rules).unwrap_or_default();
            if !told.text.is_empty() {
                println!("{}", json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": told.text } }));
            }
            return;
        }
        Some("Elicitation") => {
            let form = form_of(&v);
            let req = Request { program: "Claude Code".into(), started_by: foreground::hook_started_by(), tool: form.server.clone(), ..about(&v, form.request()) };
            let resp = ask_daemon(&req);
            log_invocation(&format!("event=Elicitation project={} decision={:?}", req.project, resp.decision));
            if let Some(url) = form.url.as_ref().filter(|_| resp.decision == Decision::Allow) {
                open_page(url);
            }
            if let Some(out) = form_to_output(&form, &resp) {
                println!("{out}");
            }
            return;
        }
        _ => {}
    }

    // Default (PermissionRequest): show the box, pipe the decision back.
    let req = Request {
        program: match provider { Provider::Claude => "Claude Code", Provider::Codex => "Codex" }.into(),
        started_by: foreground::hook_started_by(),
        // Codex suggests nothing, and refuses an answer that has permissions in it.
        for_session: match provider { Provider::Claude => protocol::permission::for_session(&v["permission_suggestions"]).1, Provider::Codex => String::new() },
        takes_reason: true,
        ..parse_hook_input(&v)
    };
    let resp = ask_daemon(&req);
    let note = if resp.answers.is_empty() || req.kind == RequestKind::Approval { format!("{:?}", resp.decision) } else { "Answered".into() };
    log_invocation(&format!("tool={} project={} decision={note}", req.tool, req.project));
    // Ask => print nothing (defer to the interactive prompt). Allow/Deny => emit the JSON.
    if let Some(out) = response_to_output(&resp, &req.tool, &v["tool_input"], &v["permission_suggestions"]) {
        let _ = writeln!(std::io::stdout(), "{out}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Decision, RequestKind};
    use serde_json::json;

    #[test]
    fn a_turn_stops_a_command_only_when_it_says_so() {
        let turn = |go, say: &str| turn_to_output(&Turn { go, id: 1, say: say.into() }).map(|v| v["hookSpecificOutput"].clone());
        assert_eq!(turn(true, ""), None);
        assert_eq!(turn(true, "note"), Some(json!({ "hookEventName": "PreToolUse", "additionalContext": "note" })));
        assert_eq!(turn(false, "busy"),
            Some(json!({ "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "busy" })));
    }

    #[test]
    fn parses_a_bash_tool_use() {
        let v = json!({
            "tool_name": "Bash",
            "cwd": r"C:\Users\me\Git Repos\Mouse Alerts",
            "tool_input": { "command": "npm test", "description": "Run the test suite" }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Approval);
        assert_eq!(req.tool, "Bash");
        assert_eq!(req.project, "Mouse Alerts");
        assert_eq!(req.summary, "Run the test suite");
        assert_eq!(req.detail, "npm test");
    }

    #[test]
    fn parses_a_write_tool_use_using_file_path_as_detail() {
        let v = json!({
            "tool_name": "Write",
            "cwd": "/home/x/proj",
            "tool_input": { "file_path": "/home/x/proj/src/a.rs" }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.detail, "/home/x/proj/src/a.rs");
        assert_eq!(req.project, "proj");
    }

    #[test]
    fn stop_event_builds_a_waiting_notification() {
        let v = json!({
            "hook_event_name": "Stop",
            "cwd": r"C:\Users\me\Git Repos\Mouse Alerts",
            "last_assistant_message": "All done — over to you."
        });
        let req = stop_notification(&v, Provider::Claude, None);
        assert_eq!(req.kind, RequestKind::Notification);
        assert_eq!(req.project, "Mouse Alerts");
        assert_eq!(req.summary, "Claude is waiting for you");
    }

    #[test]
    fn requests_say_which_session_and_sub_agent_they_came_from() {
        let from_sub = parse_hook_input(&json!({
            "hook_event_name": "PermissionRequest", "session_id": "s1",
            "agent_id": "ab41", "agent_type": "general-purpose",
            "tool_name": "Bash", "cwd": "/p", "tool_input": { "command": "mkdir x" }
        }));
        assert_eq!((from_sub.session_id.as_str(), from_sub.agent_id.as_str(), from_sub.helper.as_str()), ("s1", "ab41", "general-purpose"));
        let main = parse_hook_input(&json!({ "session_id": "s1", "tool_name": "Bash", "cwd": "/p", "tool_input": {} }));
        assert!(main.agent_id.is_empty() && main.helper.is_empty());
        let stop = stop_notification(&json!({ "session_id": "s2", "cwd": "/p" }), Provider::Claude, None);
        assert_eq!(stop.session_id, "s2");
    }

    #[test]
    fn what_a_script_runs_is_no_news() {
        let meta = |source: Value| json!({ "type": "session_meta", "payload": { "source": source } }).to_string() + "\n{}";
        let kept = json!({ "transcript_path": "x.jsonl" });
        let codex = |transcript: Option<&str>| is_one_shot(&kept, Provider::Codex, transcript, None);
        assert!(codex(Some(&meta(json!("exec")))));
        assert!(!codex(Some(&meta(json!("cli")))) && !codex(Some(&meta(json!({ "subagent": "review" })))));
        assert!(!codex(None) && !codex(Some("not json"))); // there is one, but it can't be read
        let ephemeral = json!({ "transcript_path": null });
        assert!(is_one_shot(&ephemeral, Provider::Codex, None, None));
        assert!(!is_one_shot(&ephemeral, Provider::Claude, None, Some("cli")));
        assert!(is_one_shot(&kept, Provider::Claude, None, Some("sdk-cli"))); // claude -p
    }

    #[test]
    fn codex_provider_changes_waiting_copy() {
        let provider = provider_from_args(
            ["mouse-alerts-hook.exe", "--provider", "codex"].into_iter().map(String::from),
        );
        assert!(provider == Provider::Codex);
        let req = stop_notification(&json!({ "cwd": r"C:\proj" }), provider, None);
        assert_eq!(req.summary, "Codex is waiting for you");
    }

    #[test]
    fn ask_question_tool_is_marked_as_question() {
        let v = json!({ "tool_name": "AskUserQuestion", "cwd": "/p", "tool_input": {} });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Question);
        assert_eq!(req.summary, "Claude has a question for you"); // fallback when malformed
    }

    #[test]
    fn askuserquestion_carries_every_question() {
        let v = json!({
            "tool_name": "AskUserQuestion", "cwd": "/p",
            "tool_input": { "questions": [
                { "question": "Pick one", "options": [
                    { "label": "Postgres", "description": "Relational, robust" }, { "label": "SQLite" } ] },
                { "question": "Pick many", "multiSelect": true, "options": [ { "label": "C", "description": "" } ] }
            ] }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.questions.len(), 2);
        assert_eq!(req.questions[0].question, "Pick one");
        assert_eq!(req.questions[0].options[0].description, "Relational, robust");
        assert_eq!(req.questions[0].options[1].label, "SQLite");
        assert!(!req.questions[0].multi_select && req.questions[1].multi_select);
    }

    #[test]
    fn allow_maps_to_permissionrequest_allow() {
        let out = response_to_output(&Decision::Allow.into(), "Bash", &json!({}), &Value::Null).expect("allow emits JSON");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(out["hookSpecificOutput"]["decision"], json!({ "behavior": "allow" }));
    }

    #[test]
    fn answers_go_back_inside_the_question_that_was_asked() {
        let input = json!({ "questions": [
            { "question": "Which DB?", "header": "DB", "options": [{ "label": "SQLite", "description": "" }] },
            { "question": "Which days?", "header": "Days", "options": [], "multiSelect": true },
        ]});
        let resp = Response { decision: Decision::Allow, answers: vec!["SQLite".into(), "Mon, Tue".into()] };
        let out = response_to_output(&resp, "AskUserQuestion", &input, &Value::Null).unwrap();
        let decision = &out["hookSpecificOutput"]["decision"];
        assert_eq!(decision["behavior"], "allow");
        assert_eq!(decision["updatedInput"]["questions"], input["questions"]);
        assert_eq!(decision["updatedInput"]["answers"], json!({ "Which DB?": "SQLite", "Which days?": "Mon, Tue" }));
    }

    #[test]
    fn deny_maps_to_permissionrequest_deny() {
        let out = response_to_output(&Decision::Deny.into(), "Bash", &json!({}), &Value::Null).expect("deny emits JSON");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(out["hookSpecificOutput"]["decision"]["behavior"], "deny");
    }

    #[test]
    fn a_reason_and_a_yes_for_the_session_reach_claude() {
        let decided = |decision, answer: &str, tool: &str, suggested: &Value| {
            let resp = Response { decision, answers: vec![answer.into()] };
            response_to_output(&resp, tool, &json!({ "plan": "x" }), suggested).unwrap()["hookSpecificOutput"]["decision"].clone()
        };
        assert_eq!(decided(Decision::Deny, " use staging ", "Bash", &Value::Null), json!({ "behavior": "deny", "message": "The user said no, and wrote: use staging" }));
        assert_eq!(decided(Decision::Deny, "  ", "Bash", &Value::Null), json!({ "behavior": "deny" }));
        // Only for this session, and never a mode that asks for nothing.
        let suggested = json!([
            { "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "npm test:*" }], "destination": "localSettings" },
            { "type": "setMode", "mode": "bypassPermissions", "destination": "session" },
        ]);
        let rule = json!([{ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "npm test:*" }], "destination": "session" }]);
        assert_eq!(decided(Decision::Allow, "session", "Bash", &suggested), json!({ "behavior": "allow", "updatedPermissions": rule }));
        assert_eq!(decided(Decision::Allow, "session", PLAN, &suggested), json!({ "behavior": "allow", "updatedInput": { "plan": "x" }, "updatedPermissions": rule }));
    }

    #[test]
    fn ask_emits_no_output_so_terminal_prompt_shows() {
        // PermissionRequest has no "ask" behavior: deferring means writing nothing.
        assert!(response_to_output(&Decision::Ask.into(), "Bash", &json!({}), &Value::Null).is_none());
    }

    #[test]
    fn a_plan_is_shown_and_goes_back_whole() {
        let input = json!({ "plan": "# Do it", "planFilePath": "x.md" });
        let req = parse_hook_input(&json!({ "tool_name": "ExitPlanMode", "cwd": "/p", "tool_input": input }));
        assert_eq!((req.plan, req.detail.as_str()), (true, "# Do it"));
        assert_eq!(response_to_output(&Decision::Allow.into(), PLAN, &input, &Value::Null).unwrap()["hookSpecificOutput"]["decision"], json!({ "behavior": "allow", "updatedInput": input }));
        assert!(response_to_output(&Decision::Deny.into(), PLAN, &input, &Value::Null).unwrap()["hookSpecificOutput"]["decision"]["updatedInput"].is_null());
    }

    #[test]
    fn shows_what_changes_and_which_connected_tool() {
        let ask = |tool: &str, input: Value| parse_hook_input(&json!({ "tool_name": tool, "cwd": "/p", "tool_input": input }));
        assert_eq!(ask("Edit", json!({ "file_path": "a", "old_string": "1", "new_string": "2" })).diff, "-1\n+2");
        assert_eq!(ask("mcp__github__create_issue", json!({ "title": "x" })).summary, "Use github: create issue");
        let search = ask("WebSearch", json!({ "mode": "standard", "query": "pear" }));
        assert_eq!((search.summary.as_str(), search.detail.as_str()), ("Search the web", "pear"));
        assert_eq!(ask("mcp__a__b", json!({})).detail, "");
    }

    #[test]
    fn says_why_claude_stopped() {
        let v = json!({ "error": "rate_limit", "last_assistant_message": "You've hit your limit" });
        assert_eq!(failure(&v), "Claude Code stopped with an error: You've hit your limit");
        assert_eq!(failure(&json!({ "error": "server_error", "error_details": "" })), "Claude Code stopped with an error: server_error");
    }

    #[test]
    fn a_connected_tool_gets_its_answer() {
        let form = form_of(&json!({ "mcp_server_name": "github", "message": "?", "mode": "form", "requested_schema": { "properties": { "title": { "type": "string" } } } }));
        let resp = Response { decision: Decision::Allow, answers: vec!["Broken".into()] };
        assert_eq!(form_to_output(&form, &resp).unwrap(), json!({ "hookSpecificOutput": { "hookEventName": "Elicitation", "action": "accept", "content": { "title": "Broken" } } }));
        assert!(form_to_output(&form, &Decision::Ask.into()).is_none());
    }

    #[test]
    fn stop_uses_last_assistant_message_field_when_present() {
        let v = json!({
            "hook_event_name": "Stop",
            "cwd": r"C:\proj\Mouse Alerts",
            "last_assistant_message": "Choose: 1. Subagent-Driven development"
        });
        let req = stop_notification(&v, Provider::Claude, None);
        assert_eq!(req.last_message, "Choose: 1. Subagent-Driven development");
    }

    #[test]
    fn extract_last_assistant_message_reads_last_assistant_text() {
        // Two assistant messages; the LAST one wins. User lines are ignored.
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"hi"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"first"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"the last one"}]}}"#, "\n",
        );
        assert_eq!(extract_last_assistant_message(jsonl).as_deref(), Some("the last one"));
    }

    #[test]
    fn extract_last_assistant_message_none_when_no_assistant() {
        let jsonl = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"hi"}]}}"#;
        assert_eq!(extract_last_assistant_message(jsonl), None);
    }

    #[test]
    fn detects_background_tasks_flag() {
        assert!(!has_background_tasks(&json!({})));
        assert!(!has_background_tasks(&json!({"background_tasks": serde_json::Value::Null})));
        assert!(!has_background_tasks(&json!({"background_tasks": []})));
        assert!(!has_background_tasks(&json!({"background_tasks": "x"})));
        assert!(has_background_tasks(&json!({"background_tasks": [{"id": 1}]})));
    }

    #[test]
    fn stop_notification_carries_background_tasks_flag() {
        let v = json!({"hook_event_name": "Stop", "cwd": "/p", "background_tasks": [{"id": 1}]});
        assert!(stop_notification(&v, Provider::Claude, None).has_background_tasks);
        let v2 = json!({"hook_event_name": "Stop", "cwd": "/p"});
        assert!(!stop_notification(&v2, Provider::Claude, None).has_background_tasks);
    }

    #[test]
    fn resolve_project_uses_dot_git_at_cwd() {
        // Predicate true for the first ancestor (cwd itself) → returns cwd's basename + path.
        let (name, dir) = resolve_project_with(r"C:\proj\Mouse Alerts", |_| true);
        assert_eq!(name, "Mouse Alerts");
        assert_eq!(dir, r"C:\proj\Mouse Alerts");
    }

    #[test]
    fn resolve_project_walks_up_to_the_git_root() {
        let root = r"C:\Users\me\Mouse Alerts";
        let (name, dir) = resolve_project_with(
            r"C:\Users\me\Mouse Alerts\app\src",
            |p| p == std::path::Path::new(root),
        );
        assert_eq!(name, "Mouse Alerts");
        assert_eq!(dir, root);
    }

    #[test]
    fn resolve_project_falls_back_to_cwd_when_no_git() {
        let (name, dir) = resolve_project_with(r"C:\Users\me\Mouse Alerts\app", |_| false);
        assert_eq!(name, "app");
        assert_eq!(dir, r"C:\Users\me\Mouse Alerts\app");
    }

    #[test]
    fn resolve_project_handles_empty_cwd() {
        // The only ancestor is the empty path (skipped) → fallback to ("", "").
        let (name, dir) = resolve_project_with("", |_| true);
        assert_eq!(name, "");
        assert_eq!(dir, "");
    }

    #[test]
    fn resolve_project_handles_unix_separators() {
        let (name, dir) = resolve_project_with(
            "/home/me/proj/sub",
            |p| p == std::path::Path::new("/home/me/proj"),
        );
        assert_eq!(name, "proj");
        assert_eq!(dir, "/home/me/proj");
    }

}
