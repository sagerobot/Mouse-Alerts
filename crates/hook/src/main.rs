use protocol::{
    read_frame, write_frame, AgentStatus, Decision, ModMessage, ReplyAnswer, QuestionOption, QuestionSpec, Request, RequestKind,
    Response, PIPE_NAME,
};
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
    } else {
        // detail: prefer command, then file_path/path/url, else compact JSON of the input.
        let detail = input["command"].as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["notebook_path"].as_str())
            .or_else(|| input["path"].as_str())
            .or_else(|| input["url"].as_str())
            .map(String::from)
            .unwrap_or_else(|| input.to_string());
        let summary = input["description"].as_str().unwrap_or("").to_string();
        (RequestKind::Approval, summary, detail, Vec::new())
    };

    let (project, project_dir) = resolve_project(&cwd);
    Request {
        kind, project, project_dir, tool, summary, detail, questions,
        session_id: v["session_id"].as_str().unwrap_or("").to_string(),
        agent_id: v["agent_id"].as_str().unwrap_or("").to_string(),
        ..Default::default()
    }
}

/// Map the user's box decision to the `PermissionRequest` hook's stdout JSON.
///
/// `PermissionRequest` only understands `allow`/`deny`; to defer to Claude Code's normal
/// interactive prompt the hook must write NOTHING and exit 0 (there is no `ask` behavior).
/// So Ask returns `None` and `main` prints nothing.
///
/// An answered question is an `allow` whose `updatedInput` is the tool's own `input` plus `answers`,
/// by question text: Claude Code then doesn't ask it again in the terminal.
fn response_to_output(resp: &Response, input: &Value) -> Option<Value> {
    let behavior = match resp.decision {
        Decision::Allow => "allow",
        Decision::Deny => "deny",
        Decision::Ask => return None, // fall through to the terminal prompt
    };
    let mut decision = json!({ "behavior": behavior });
    if !resp.answers.is_empty() {
        let mut updated = input.clone();
        updated["answers"] = input["questions"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
            .zip(&resp.answers)
            .map(|(q, answer)| (q["question"].as_str().unwrap_or("").to_string(), json!(answer)))
            .collect();
        decision["updatedInput"] = updated;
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
    notify_daemon(&ModMessage::Status(AgentStatus {
        session_id, state, at,
        project: resolve_project(&rest.next().unwrap_or_default()).0,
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
fn listen(session_id: String) {
    const RETRY: std::time::Duration = std::time::Duration::from_secs(5);
    /// Then the mod starts us again; Claude Code allows a process 10 minutes, and a line may be held for 9.
    const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(30);
    let started = std::time::Instant::now();
    let mut answer = None;
    while answer.is_none() && started.elapsed() < GIVE_UP {
        answer = open_pipe().and_then(|mut pipe| {
            write_frame(&mut pipe, &ModMessage::Listen { session_id: session_id.clone() })?;
            read_frame::<_, ReplyAnswer>(&mut pipe)
        }).ok();
        if answer.is_none() {
            std::thread::sleep(RETRY);
        }
    }
    println!("{}", json!(answer.unwrap_or(ReplyAnswer { again: true, ..Default::default() })));
}

/// Whether a reply typed in the box can reach this session: our mod announces itself through the
/// first variable (`2` if it takes pictures too), and a one-shot `claude -p` run ends without ever taking another prompt.
fn can_reply(mod_flag: Option<&str>, entrypoint: Option<&str>) -> bool {
    matches!(mod_flag, Some("1" | "2")) && entrypoint != Some("sdk-cli")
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

/// AI-context window: keep at most this many recent messages, each capped to `MAX_MSG_CHARS`.
const MAX_RECENT_MSGS: usize = 4;
const MAX_MSG_CHARS: usize = 2000;

/// Keep the LAST `max` chars of `s` (newest-biased truncation for long messages).
fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { s.chars().skip(n - max).collect() }
}

/// Collect the last up-to-4 user/assistant text messages (≈ two exchanges) from a Claude Code
/// transcript (JSONL), oldest first, each truncated to 2,000 chars keeping the newest end.
/// User `content` can be a plain string or an array of blocks; non-text blocks are skipped.
/// Consecutive same-role messages are merged (joined with "\n") BEFORE taking the tail-4 —
/// real agentic turns emit many consecutive assistant lines, and without merging first the
/// user's actual request falls out of the window entirely. Truncation is applied AFTER
/// merging, per resulting message.
fn extract_recent_messages(jsonl: &str) -> Vec<protocol::RecentMessage> {
    let mut msgs: Vec<protocol::RecentMessage> = Vec::new();
    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let role = match v["type"].as_str() {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => continue,
        };
        let content = &v["message"]["content"];
        let text: String = if let Some(s) = content.as_str() {
            s.to_string()
        } else if let Some(arr) = content.as_array() {
            arr.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("")
        } else {
            String::new()
        };
        if text.is_empty() { continue; }
        if let Some(last) = msgs.last_mut() {
            let last: &mut protocol::RecentMessage = last;
            if last.role == role {
                last.text.push('\n');
                last.text.push_str(&text);
                continue;
            }
        }
        msgs.push(protocol::RecentMessage { role: role.into(), text });
    }
    let skip = msgs.len().saturating_sub(MAX_RECENT_MSGS);
    msgs.into_iter()
        .skip(skip)
        .map(|mut m| { m.text = tail_chars(&m.text, MAX_MSG_CHARS); m })
        .collect()
}

/// Context for AI suggestions/summary: the transcript tail (real exchanges), with the Stop
/// payload's authoritative `last_assistant_message` spliced in as the newest assistant entry.
///
/// The transcript file frequently LAGS at Stop time — Claude Code fires the Stop hook before
/// flushing the turn's final assistant message to the JSONL — so `extract_recent_messages`
/// alone yields a tail whose last ASSISTANT line is one message stale. The AI summary and
/// suggestions are generated from this context, so without the splice they describe the
/// PREVIOUS message (`read_last_message` already dodges this by preferring the field).
/// `transcript` is the pre-read transcript contents (the caller reads the file at most once).
fn read_recent_messages(v: &Value, transcript: Option<&str>) -> Vec<protocol::RecentMessage> {
    let mut msgs = transcript.map(extract_recent_messages).unwrap_or_default();
    if let Some(field) = v["last_assistant_message"].as_str().filter(|s| !s.is_empty()) {
        let field = tail_chars(field, MAX_MSG_CHARS);
        // Skip the splice when the transcript already caught up (its tail equals the field, or
        // one is a suffix of the other after truncation) — else we'd duplicate the last line.
        let already_current = msgs.last().is_some_and(|m| {
            m.role == "assistant"
                && (m.text == field || field.ends_with(m.text.as_str()) || m.text.ends_with(field.as_str()))
        });
        if !already_current {
            msgs.push(protocol::RecentMessage { role: "assistant".into(), text: field });
            let skip = msgs.len().saturating_sub(MAX_RECENT_MSGS);
            msgs.drain(..skip);
        }
    }
    msgs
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

/// Build the provider-specific fire-and-forget waiting alert from a Stop payload.
fn stop_notification(v: &Value, provider: Provider) -> Request {
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let (project, project_dir) = resolve_project(&cwd);
    // Read the transcript file AT MOST ONCE; both helpers share the contents.
    let transcript = v["transcript_path"].as_str().and_then(|p| std::fs::read_to_string(p).ok());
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
        last_message: read_last_message(v, transcript.as_deref()),
        has_background_tasks: has_background_tasks(v),
        recent_messages: read_recent_messages(v, transcript.as_deref()),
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
        (Some("--await-reply"), Some(session)) => return await_reply(session),
        (Some("--listen"), Some(session)) => return listen(session),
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

    // Stop: Claude finished a turn. Fire a non-blocking alert and exit WITHOUT any stdout —
    // a Stop hook that writes decision JSON could prevent Claude from stopping.
    if v["hook_event_name"].as_str() == Some("Stop") {
        let mut req = stop_notification(&v, provider);
        let mod_flag = std::env::var("MOUSE_ALERTS_REPLY").ok();
        req.can_reply = !req.session_id.is_empty()
            && can_reply(mod_flag.as_deref(), std::env::var("CLAUDE_CODE_ENTRYPOINT").ok().as_deref());
        req.can_attach = req.can_reply && mod_flag.as_deref() == Some("2");
        log_invocation(&format!("event=Stop project={} -> notify", req.project));
        notify_daemon(&req);
        return;
    }

    // Default (PermissionRequest): show the box, pipe the decision back.
    let req = parse_hook_input(&v);
    let resp = ask_daemon(&req);
    let note = if resp.answers.is_empty() { format!("{:?}", resp.decision) } else { "Answered".into() };
    log_invocation(&format!("tool={} project={} decision={note}", req.tool, req.project));
    // Ask => print nothing (defer to the interactive prompt). Allow/Deny => emit the JSON.
    if let Some(out) = response_to_output(&resp, &v["tool_input"]) {
        let _ = writeln!(std::io::stdout(), "{out}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Decision, RequestKind};
    use serde_json::json;

    #[test]
    fn parses_a_bash_tool_use() {
        let v = json!({
            "tool_name": "Bash",
            "cwd": r"C:\Users\sager\Git Repos\Mouse Alerts",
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
            "cwd": r"C:\Users\sager\Git Repos\Mouse Alerts",
            "last_assistant_message": "All done — over to you."
        });
        let req = stop_notification(&v, Provider::Claude);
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
        assert_eq!((from_sub.session_id.as_str(), from_sub.agent_id.as_str()), ("s1", "ab41"));
        let main = parse_hook_input(&json!({ "session_id": "s1", "tool_name": "Bash", "cwd": "/p", "tool_input": {} }));
        assert!(main.agent_id.is_empty());
        let stop = stop_notification(&json!({ "session_id": "s2", "cwd": "/p" }), Provider::Claude);
        assert_eq!(stop.session_id, "s2");
    }

    #[test]
    fn replies_need_the_mod_and_a_session_that_stays_open() {
        assert!(can_reply(Some("1"), Some("cli")));
        assert!(can_reply(Some("1"), Some("claude-vscode")));
        assert!(!can_reply(Some("1"), Some("sdk-cli"))); // claude -p
        assert!(!can_reply(None, Some("cli")));
        assert!(can_reply(Some("2"), Some("cli")));
    }

    #[test]
    fn codex_provider_changes_waiting_copy() {
        let provider = provider_from_args(
            ["mouse-alerts-hook.exe", "--provider", "codex"].into_iter().map(String::from),
        );
        assert!(provider == Provider::Codex);
        let req = stop_notification(&json!({ "cwd": r"C:\proj" }), provider);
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
        let out = response_to_output(&Decision::Allow.into(), &json!({})).expect("allow emits JSON");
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
        let out = response_to_output(&resp, &input).unwrap();
        let decision = &out["hookSpecificOutput"]["decision"];
        assert_eq!(decision["behavior"], "allow");
        assert_eq!(decision["updatedInput"]["questions"], input["questions"]);
        assert_eq!(decision["updatedInput"]["answers"], json!({ "Which DB?": "SQLite", "Which days?": "Mon, Tue" }));
    }

    #[test]
    fn deny_maps_to_permissionrequest_deny() {
        let out = response_to_output(&Decision::Deny.into(), &json!({})).expect("deny emits JSON");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(out["hookSpecificOutput"]["decision"]["behavior"], "deny");
    }

    #[test]
    fn ask_emits_no_output_so_terminal_prompt_shows() {
        // PermissionRequest has no "ask" behavior: deferring means writing nothing.
        assert!(response_to_output(&Decision::Ask.into(), &json!({})).is_none());
    }

    #[test]
    fn stop_uses_last_assistant_message_field_when_present() {
        let v = json!({
            "hook_event_name": "Stop",
            "cwd": r"C:\proj\Mouse Alerts",
            "last_assistant_message": "Choose: 1. Subagent-Driven development"
        });
        let req = stop_notification(&v, Provider::Claude);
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
        assert!(stop_notification(&v, Provider::Claude).has_background_tasks);
        let v2 = json!({"hook_event_name": "Stop", "cwd": "/p"});
        assert!(!stop_notification(&v2, Provider::Claude).has_background_tasks);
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

    #[test]
    fn extract_recent_messages_takes_last_four_in_order() {
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"m1"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m2"}]}}"#, "\n",
            r#"{"type":"user","message":{"role":"user","content":"m3 plain string"}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m4"}]}}"#, "\n",
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"m5"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m6"}]}}"#, "\n",
        );
        let msgs = extract_recent_messages(jsonl);
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0].text, "m3 plain string"); // plain-string user content works
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[3].text, "m6");
    }

    #[test]
    fn extract_recent_messages_skips_non_text_and_unparseable_lines() {
        let jsonl = concat!(
            "not json\n",
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"x"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"only me"}]}}"#, "\n",
        );
        let msgs = extract_recent_messages(jsonl);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].text, "only me");
    }

    #[test]
    fn recent_messages_truncate_keeping_the_tail() {
        assert_eq!(tail_chars("abcdef", 4), "cdef");
        assert_eq!(tail_chars("abc", 4), "abc");
        let long = "x".repeat(3000);
        let jsonl = format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"{long}"}}]}}}}"#
        );
        let msgs = extract_recent_messages(&jsonl);
        assert_eq!(msgs[0].text.chars().count(), 2000);
    }

    #[test]
    fn read_recent_messages_falls_back_to_last_assistant_field() {
        // No transcript -> use last_assistant_message as a single assistant message.
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "over to you" });
        let msgs = read_recent_messages(&v, None);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].role, "assistant");
        assert_eq!(msgs[0].text, "over to you");
    }

    #[test]
    fn read_recent_messages_falls_back_when_transcript_yields_nothing() {
        // Transcript present but nothing extractable -> fall back to last_assistant_message.
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "over to you" });
        let msgs = read_recent_messages(&v, Some("not json at all"));
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].role, "assistant");
        assert_eq!(msgs[0].text, "over to you");
    }

    #[test]
    fn read_recent_messages_splices_fresh_field_over_stale_transcript_tail() {
        // The transcript lags at Stop time (Claude Code hasn't flushed the final assistant
        // message yet), so its last ASSISTANT line is one message behind. The authoritative
        // `last_assistant_message` field must become the newest assistant entry, else the AI
        // summary/suggestions describe the PREVIOUS message.
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":"do the thing"}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"PREVIOUS message"}]}}"#,
        );
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "CURRENT message" });
        let msgs = read_recent_messages(&v, Some(jsonl));
        let last = msgs.last().expect("non-empty");
        assert_eq!(last.role, "assistant");
        assert_eq!(last.text, "CURRENT message"); // fresh field, not the stale transcript tail
        // Prior context is still present (the user's request survives for the AI).
        assert!(msgs.iter().any(|m| m.role == "user" && m.text == "do the thing"));
    }

    #[test]
    fn read_recent_messages_does_not_duplicate_when_transcript_is_current() {
        // When the transcript DID flush in time, its tail already equals the field — don't
        // append a duplicate assistant line.
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":"do it"}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"all done"}]}}"#,
        );
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "all done" });
        let msgs = read_recent_messages(&v, Some(jsonl));
        assert_eq!(msgs.iter().filter(|m| m.role == "assistant" && m.text == "all done").count(), 1);
        assert_eq!(msgs.last().unwrap().text, "all done");
    }

    #[test]
    fn stop_notification_carries_recent_messages() {
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "pick 1 or 2" });
        let req = stop_notification(&v, Provider::Claude);
        assert_eq!(req.recent_messages.len(), 1);
        assert_eq!(req.recent_messages[0].text, "pick 1 or 2");
    }

    #[test]
    fn consecutive_same_role_messages_merge_so_user_context_survives() {
        // user ask, then a long agentic turn (4 assistant text lines): merging keeps the user msg.
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"please fix the login bug"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"a1"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"a2"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"a3"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"a4 final"}]}}"#, "\n",
        );
        let msgs = extract_recent_messages(jsonl);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[0].text, "please fix the login bug");
        assert_eq!(msgs[1].role, "assistant");
        assert_eq!(msgs[1].text, "a1\na2\na3\na4 final");
    }
}
