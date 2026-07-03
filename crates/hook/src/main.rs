use protocol::{read_frame, write_frame, Decision, Request, RequestKind, Response, PIPE_NAME};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{Read, Write};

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

    let (kind, summary, detail, options, questions) = if tool == "AskUserQuestion" {
        // Show the actual question and its option labels so the user can read what's being
        // asked at the cursor, then go answer in the terminal. Also carry the FULL
        // questions[] array (multiple questions + multiSelect) for the box's own UI.
        let all = input["questions"].as_array().cloned().unwrap_or_default();
        let build_opts = |q: &Value| -> Vec<protocol::QuestionOption> {
            q["options"].as_array().map(|arr| arr.iter().map(|o| protocol::QuestionOption {
                label: o["label"].as_str().unwrap_or("").to_string(),
                description: o["description"].as_str().unwrap_or("").to_string(),
            }).collect()).unwrap_or_default()
        };
        let questions: Vec<protocol::QuestionSpec> = all.iter().map(|q| protocol::QuestionSpec {
            question: q["question"].as_str().unwrap_or("").to_string(),
            options: build_opts(q),
            multi_select: q["multiSelect"].as_bool().unwrap_or(false),
        }).collect();
        let q0 = &input["questions"][0];
        let summary = q0["question"].as_str().unwrap_or("Claude has a question for you").to_string();
        let opts = build_opts(q0);
        let detail = opts.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join("\n");
        (RequestKind::Question, summary, detail, opts, questions)
    } else {
        // detail: prefer command, then file_path/path/url, else compact JSON of the input.
        let detail = input["command"].as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["path"].as_str())
            .or_else(|| input["url"].as_str())
            .map(String::from)
            .unwrap_or_else(|| input.to_string());
        let summary = input["description"].as_str().unwrap_or("").to_string();
        (RequestKind::Approval, summary, detail, Vec::new(), Vec::new())
    };

    let (project, project_dir) = resolve_project(&cwd);
    Request { kind, project, project_dir, tool, summary, detail, last_message: String::new(), has_background_tasks: false, options, questions, recent_messages: Vec::new() }
}

/// Map the user's box decision to the `PermissionRequest` hook's stdout JSON.
///
/// `PermissionRequest` only understands `allow`/`deny`; to defer to Claude Code's normal
/// interactive prompt the hook must write NOTHING and exit 0 (there is no `ask` behavior).
/// So Ask returns `None` and `main` prints nothing.
fn decision_to_output(d: Decision) -> Option<Value> {
    let behavior = match d {
        Decision::Allow => "allow",
        Decision::Deny => "deny",
        Decision::Ask => return None, // fall through to the terminal prompt
    };
    Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": { "behavior": behavior }
        }
    }))
}

/// Talk to the daemon. Any failure returns Ask (fail-safe).
fn ask_daemon(req: &Request) -> Decision {
    let mut pipe = match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
        Ok(p) => p,
        Err(_) => return Decision::Ask,
    };
    if write_frame(&mut pipe, req).is_err() {
        return Decision::Ask;
    }
    match read_frame::<_, Response>(&mut pipe) {
        Ok(resp) => resp.decision,
        Err(_) => Decision::Ask,
    }
}

/// Fire-and-forget: hand a request to the daemon and return WITHOUT waiting for a response.
/// Used for Stop notifications — the Stop hook must not block Claude from ending its turn,
/// so we just push the alert and exit. `write_frame` flushes before the pipe is dropped.
fn notify_daemon(req: &Request) {
    if let Ok(mut pipe) = OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
        let _ = write_frame(&mut pipe, req);
    }
}

/// Append a one-line diagnostic to `%TEMP%\mouse-alerts-hook.log` (best-effort, never fails
/// the hook). Records tool/project/decision — NOT the full tool input — so it's safe to
/// leave on and useful for confirming the hook is firing.
fn log_invocation(note: &str) {
    let dir = std::env::var("TEMP")
        .or_else(|_| std::env::var("TMP"))
        .unwrap_or_else(|_| ".".to_string());
    let path = std::path::Path::new(&dir).join("mouse-alerts-hook.log");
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

/// Best-effort: read Claude's last message for the Stop payload — prefer the inline
/// `last_assistant_message` field, else parse it from the transcript file.
fn read_last_message(v: &Value) -> String {
    if let Some(s) = v["last_assistant_message"].as_str() {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if let Some(path) = v["transcript_path"].as_str() {
        if let Ok(contents) = std::fs::read_to_string(path) {
            if let Some(msg) = extract_last_assistant_message(&contents) {
                return msg;
            }
        }
    }
    String::new()
}

/// True iff the Stop payload carries a non-empty `background_tasks` array (Claude ended its
/// turn only to wait on background work). Absent / null / empty / non-array → false. Pure.
fn has_background_tasks(v: &Value) -> bool {
    v["background_tasks"].as_array().map_or(false, |a| !a.is_empty())
}

/// Build the fire-and-forget "Claude is waiting for you" alert from a Stop payload.
fn stop_notification(v: &Value) -> Request {
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let (project, project_dir) = resolve_project(&cwd);
    Request {
        kind: RequestKind::Notification,
        project,
        project_dir,
        tool: String::new(),
        summary: "Claude is waiting for you".to_string(),
        detail: String::new(),
        last_message: read_last_message(v),
        has_background_tasks: has_background_tasks(v),
        options: Vec::new(),
        questions: Vec::new(),
        recent_messages: Vec::new(),
    }
}

fn main() {
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return; // can't read input → emit nothing (defer / no-op), exit 0
    }
    let v: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return, // not JSON → no-op, exit 0
    };

    // Stop: Claude finished a turn. Fire a non-blocking alert and exit WITHOUT any stdout —
    // a Stop hook that writes decision JSON could prevent Claude from stopping.
    if v["hook_event_name"].as_str() == Some("Stop") {
        let req = stop_notification(&v);
        log_invocation(&format!("event=Stop project={} -> notify", req.project));
        notify_daemon(&req);
        return;
    }

    // Default (PermissionRequest): show the box, pipe the decision back.
    let req = parse_hook_input(&v);
    let d = ask_daemon(&req);
    log_invocation(&format!("tool={} project={} decision={:?}", req.tool, req.project, d));
    // Ask => print nothing (defer to the interactive prompt). Allow/Deny => emit the JSON.
    if let Some(out) = decision_to_output(d) {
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
        let req = stop_notification(&v);
        assert_eq!(req.kind, RequestKind::Notification);
        assert_eq!(req.project, "Mouse Alerts");
        assert_eq!(req.summary, "Claude is waiting for you");
    }

    #[test]
    fn ask_question_tool_is_marked_as_question() {
        let v = json!({ "tool_name": "AskUserQuestion", "cwd": "/p", "tool_input": {} });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Question);
        assert_eq!(req.summary, "Claude has a question for you"); // fallback when malformed
    }

    #[test]
    fn ask_question_extracts_question_text_and_option_labels() {
        let v = json!({
            "tool_name": "AskUserQuestion",
            "cwd": "/p",
            "tool_input": {
                "questions": [{
                    "question": "Which database should we use?",
                    "header": "DB",
                    "options": [
                        { "label": "Postgres", "description": "..." },
                        { "label": "SQLite", "description": "..." }
                    ]
                }]
            }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Question);
        assert_eq!(req.summary, "Which database should we use?");
        assert_eq!(req.detail, "Postgres\nSQLite");
    }

    #[test]
    fn parses_askuserquestion_options_with_descriptions() {
        let v = json!({
            "tool_name": "AskUserQuestion",
            "cwd": "/p",
            "tool_input": { "questions": [{
                "question": "Which database should we use?",
                "options": [
                    { "label": "Postgres", "description": "Relational, robust" },
                    { "label": "SQLite", "description": "Embedded, simple" }
                ]
            }]}
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.options.len(), 2);
        assert_eq!(req.options[0].label, "Postgres");
        assert_eq!(req.options[0].description, "Relational, robust");
        assert_eq!(req.options[1].description, "Embedded, simple");
        // detail (label join) is still produced for backward-compat rendering.
        assert_eq!(req.detail, "Postgres\nSQLite");
    }

    #[test]
    fn askuserquestion_populates_all_questions_with_multiselect() {
        let v = json!({
            "tool_name": "AskUserQuestion", "cwd": "/p",
            "tool_input": { "questions": [
                { "question": "Pick one", "multiSelect": false,
                  "options": [ { "label": "A", "description": "" }, { "label": "B", "description": "" } ] },
                { "question": "Pick many", "multiSelect": true,
                  "options": [ { "label": "C", "description": "" } ] }
            ] }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.questions.len(), 2);
        assert_eq!(req.questions[0].question, "Pick one");
        assert!(!req.questions[0].multi_select);
        assert!(req.questions[1].multi_select);
        // Back-compat: summary/options still derive from questions[0].
        assert_eq!(req.summary, "Pick one");
        assert_eq!(req.detail, "A\nB");
    }

    #[test]
    fn allow_maps_to_permissionrequest_allow() {
        let out = decision_to_output(Decision::Allow).expect("allow emits JSON");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(out["hookSpecificOutput"]["decision"]["behavior"], "allow");
    }

    #[test]
    fn deny_maps_to_permissionrequest_deny() {
        let out = decision_to_output(Decision::Deny).expect("deny emits JSON");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(out["hookSpecificOutput"]["decision"]["behavior"], "deny");
    }

    #[test]
    fn ask_emits_no_output_so_terminal_prompt_shows() {
        // PermissionRequest has no "ask" behavior: deferring means writing nothing.
        assert!(decision_to_output(Decision::Ask).is_none());
    }

    #[test]
    fn stop_uses_last_assistant_message_field_when_present() {
        let v = json!({
            "hook_event_name": "Stop",
            "cwd": r"C:\proj\Mouse Alerts",
            "last_assistant_message": "Choose: 1. Subagent-Driven development"
        });
        let req = stop_notification(&v);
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
        assert!(stop_notification(&v).has_background_tasks);
        let v2 = json!({"hook_event_name": "Stop", "cwd": "/p"});
        assert!(!stop_notification(&v2).has_background_tasks);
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
