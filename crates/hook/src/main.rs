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

    // detail: prefer command, then file_path/path/url, else compact JSON of the input.
    let detail = input["command"].as_str()
        .or_else(|| input["file_path"].as_str())
        .or_else(|| input["path"].as_str())
        .or_else(|| input["url"].as_str())
        .map(String::from)
        .unwrap_or_else(|| input.to_string());

    let summary = input["description"].as_str().unwrap_or("").to_string();

    let kind = if tool == "AskUserQuestion" {
        RequestKind::Question
    } else {
        RequestKind::Approval
    };

    Request { kind, project: basename(&cwd), project_dir: cwd, tool, summary, detail }
}

fn decision_to_output(d: Decision) -> Value {
    let (decision, reason) = match d {
        Decision::Allow => ("allow", ""),
        Decision::Deny => ("deny", "Denied from the Mouse Alerts box"),
        Decision::Ask => ("ask", ""),
    };
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": decision,
            "permissionDecisionReason": reason
        }
    })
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

fn main() {
    let mut raw = String::new();
    let decision = if std::io::stdin().read_to_string(&mut raw).is_ok() {
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => ask_daemon(&parse_hook_input(&v)),
            Err(_) => Decision::Ask,
        }
    } else {
        Decision::Ask
    };
    let out = decision_to_output(decision);
    let _ = writeln!(std::io::stdout(), "{out}");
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
    }

    #[test]
    fn allow_maps_to_permission_allow() {
        let out = decision_to_output(Decision::Allow);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "allow");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    }

    #[test]
    fn deny_maps_to_permission_deny_with_reason() {
        let out = decision_to_output(Decision::Deny);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(out["hookSpecificOutput"]["permissionDecisionReason"].is_string());
    }

    #[test]
    fn ask_maps_to_permission_ask() {
        let out = decision_to_output(Decision::Ask);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "ask");
    }
}
