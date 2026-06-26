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

fn parse_hook_input(v: &Value) -> Request {
    let tool = v["tool_name"].as_str().unwrap_or("").to_string();
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let input = &v["tool_input"];

    let (kind, summary, detail) = if tool == "AskUserQuestion" {
        // Show the actual question and its option labels so the user can read what's being
        // asked at the cursor, then go answer in the terminal.
        let q = &input["questions"][0];
        let summary = q["question"].as_str().unwrap_or("Claude has a question for you").to_string();
        let detail = q["options"].as_array()
            .map(|opts| {
                opts.iter()
                    .filter_map(|o| o["label"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        (RequestKind::Question, summary, detail)
    } else {
        // detail: prefer command, then file_path/path/url, else compact JSON of the input.
        let detail = input["command"].as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["path"].as_str())
            .or_else(|| input["url"].as_str())
            .map(String::from)
            .unwrap_or_else(|| input.to_string());
        let summary = input["description"].as_str().unwrap_or("").to_string();
        (RequestKind::Approval, summary, detail)
    };

    Request { kind, project: basename(&cwd), project_dir: cwd, tool, summary, detail }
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

fn main() {
    let mut raw = String::new();
    let read_ok = std::io::stdin().read_to_string(&mut raw).is_ok();

    let decision = if read_ok {
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => {
                let req = parse_hook_input(&v);
                let d = ask_daemon(&req);
                log_invocation(&format!("tool={} project={} decision={:?}", req.tool, req.project, d));
                d
            }
            Err(_) => {
                log_invocation("stdin was not valid JSON -> ask");
                Decision::Ask
            }
        }
    } else {
        log_invocation("could not read stdin -> ask");
        Decision::Ask
    };

    // Ask => print nothing (defer to the interactive prompt). Allow/Deny => emit the JSON.
    if let Some(out) = decision_to_output(decision) {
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
}
