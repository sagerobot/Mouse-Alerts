//! One-click Claude Code and Codex hook setup. No filesystem here — callers pass parsed JSON
//! and the hook exe path; the Tauri commands in settings_window.rs do the I/O.

use serde_json::{json, Value};

/// Substring identifying OUR hook entries (so register is idempotent and remove only strips
/// ours, never the user's other hooks).
pub const HOOK_MARKER: &str = "mouse-alerts-hook";

/// Every tool of Claude Code: whatever it needs a yes for, the user should hear of it.
pub const PERMISSION_MATCHER: &str = "*";

/// Commands, changes to files, and the tools of servers that are connected to Codex.
pub const CODEX_PERMISSION_MATCHER: &str = "^(Bash|apply_patch|Edit|Write|mcp__.*)$";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookStatus {
    NotSetUp,
    Connected,
    /// Alerts work, but our Claude Code mod is missing or outdated, so replies don't.
    RepliesOff,
    StalePath,
}

pub fn hook_status_str(s: HookStatus) -> &'static str {
    match s {
        HookStatus::NotSetUp => "notSetUp",
        HookStatus::Connected => "connected",
        HookStatus::RepliesOff => "repliesOff",
        HookStatus::StalePath => "stalePath",
    }
}

/// The events we hook. Besides the alerts: before each command, for its turn, and at each start, for the rules.
const EVENTS: [&str; 7] = ["PermissionRequest", "Stop", "PreToolUse", "SessionStart", "SubagentStart", "StopFailure", "Elicitation"];
/// A Claude Code before this one ignores ALL settings when it finds a hook in them that it doesn't know.
pub const TAKES_UNKNOWN_HOOKS: [u32; 3] = [2, 1, 101];
/// Both programs call their shells one of these.
const SHELLS: &str = "Bash|PowerShell";
/// Not when a chat goes on: then it knows them already.
const FRESH_START: &str = "startup|clear|compact";
/// In seconds. The hook answers well before.
const TURN_TIMEOUT: u32 = 600;

/// For an approval in Claude Code, which has its own prompt open meanwhile: the user can be away for long. The most it keeps to is a day.
const APPROVAL_TIMEOUT: u32 = 86_400;

/// A single hook command object with the mandatory `args:[]` (exec-form).
fn command_obj(hook_exe: &str) -> Value {
    json!({ "type": "command", "command": hook_exe, "args": [] })
}

/// Codex command hooks are shell-form. Quote the executable and tag the payload source so the
/// shared hook binary can use provider-appropriate copy.
fn codex_command_obj(hook_exe: &str) -> Value {
    let command = format!("\"{}\" --provider codex", hook_exe.replace('"', "\\\""));
    // On Windows Codex hands it to cmd.exe in a way that breaks quotes, so there it has to do without.
    let windows = without_spaces(hook_exe).map_or(command.clone(), |exe| format!("{exe} --provider codex"));
    json!({ "type": "command", "command": command, "commandWindows": windows })
}

/// The same file by the short names that Windows keeps for folders, like `GITREP~1`, if it needs them.
fn without_spaces(file: &str) -> Option<String> {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::GetShortPathNameW};
    if !file.contains(' ') {
        return Some(file.into());
    }
    let path = std::path::Path::new(file);
    let mut short = [0u16; 1024];
    // SAFETY: the buffer is as long as it says.
    let len = unsafe { GetShortPathNameW(&HSTRING::from(path.parent()?), Some(&mut short)) } as usize;
    let folder = String::from_utf16(short.get(..len).filter(|s| !s.is_empty())?).ok()?;
    let short = std::path::Path::new(&folder).join(path.file_name()?).to_string_lossy().into_owned();
    (!short.contains(' ')).then_some(short)
}

/// Does this event-array entry belong to us? (any `hooks[].command` contains the marker)
fn is_ours(entry: &Value) -> bool {
    entry["hooks"].as_array().map_or(false, |cmds| {
        cmds.iter().any(|c| c["command"].as_str().map_or(false, |s| s.contains(HOOK_MARKER)))
    })
}

/// The command path of our entry in an event array, if present.
fn our_command_path(events: &Value) -> Option<String> {
    events.as_array()?.iter().find(|e| is_ours(e))
        .and_then(|e| e["hooks"].as_array())
        .and_then(|cmds| cmds.iter().find_map(|c| {
            c["command"].as_str().filter(|s| s.contains(HOOK_MARKER)).map(String::from)
        }))
}

/// Normalize a Windows path for comparison: strip surrounding quotes/whitespace,
/// lowercase, forward slashes. (An old manual hook wraps the path in literal
/// double-quotes instead of using `args:[]` exec-form — same location, so treat equal.)
fn norm(p: &str) -> String {
    p.trim().trim_matches('"').trim().to_lowercase().replace('\\', "/")
}

/// Ensure `hooks[event]` is an array containing exactly one of OUR entries (= `ours`),
/// replacing an existing one in place or appending; non-ours entries are untouched.
fn upsert_event(hooks: &mut Value, event: &str, ours: Value) {
    debug_assert!(EVENTS.contains(&event)); // or `remove` leaves it behind
    let arr = hooks.as_object_mut().unwrap().entry(event).or_insert_with(|| json!([]));
    if !arr.is_array() { *arr = json!([]); }
    let arr = arr.as_array_mut().unwrap();
    if let Some(slot) = arr.iter_mut().find(|e| is_ours(e)) {
        *slot = ours;
    } else {
        arr.push(ours);
    }
}

/// What both programs get besides the alerts.
fn register_turns(hooks: &mut Value, command: Value) {
    let mut before = command.clone();
    before["timeout"] = json!(TURN_TIMEOUT);
    upsert_event(hooks, "PreToolUse", json!({ "matcher": SHELLS, "hooks": [before] }));
    upsert_event(hooks, "SessionStart", json!({ "matcher": FRESH_START, "hooks": [command.clone()] }));
    upsert_event(hooks, "SubagentStart", json!({ "hooks": [command] }));
}

/// Register (or update) our hook entries, merging into any existing settings. True if they were all there.
pub fn register(settings: &mut Value, hook_exe: &str) -> bool {
    let before = settings.clone();
    if !settings.is_object() { *settings = json!({}); }
    let hooks = settings.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() { *hooks = json!({}); }
    let mut approval = command_obj(hook_exe);
    approval["timeout"] = json!(APPROVAL_TIMEOUT);
    upsert_event(hooks, "PermissionRequest", json!({ "matcher": PERMISSION_MATCHER, "hooks": [approval] }));
    upsert_event(hooks, "Stop",
        json!({ "hooks": [command_obj(hook_exe)] }));
    register_turns(hooks, command_obj(hook_exe));
    *settings == before
}

/// The same for the hooks that an older Claude Code can't have: when it stops with an error, and when a connected tool asks something.
pub fn register_newer(settings: &mut Value, hook_exe: &str) -> bool {
    let before = settings.clone();
    let Some(hooks) = settings.get_mut("hooks").filter(|h| h.is_object()) else { return true };
    let mut waits = command_obj(hook_exe);
    waits["timeout"] = json!(APPROVAL_TIMEOUT);
    upsert_event(hooks, "StopFailure", json!({ "hooks": [command_obj(hook_exe)] }));
    upsert_event(hooks, "Elicitation", json!({ "hooks": [waits] }));
    *settings == before
}

/// The version in what `claude --version` says.
pub fn version_of(said: &str) -> Option<[u32; 3]> {
    let mut parts = said.split_whitespace().next()?.split('.').map(|p| p.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Register (or update) the equivalent entries in `~/.codex/hooks.json`.
pub fn register_codex(settings: &mut Value, hook_exe: &str) -> bool {
    let before = settings.clone();
    if !settings.is_object() { *settings = json!({}); }
    let hooks = settings.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() { *hooks = json!({}); }
    upsert_event(hooks, "PermissionRequest",
        json!({ "matcher": CODEX_PERMISSION_MATCHER, "hooks": [codex_command_obj(hook_exe)] }));
    upsert_event(hooks, "Stop",
        json!({ "hooks": [codex_command_obj(hook_exe)] }));
    register_turns(hooks, codex_command_obj(hook_exe));
    *settings == before
}

/// Remove only our entries; prune now-empty event arrays and an empty `hooks` object.
pub fn remove(settings: &mut Value) {
    let Some(obj) = settings.as_object_mut() else { return };
    let Some(hooks) = obj.get_mut("hooks").and_then(|h| h.as_object_mut()) else { return };
    for event in EVENTS {
        if let Some(arr) = hooks.get_mut(event).and_then(|a| a.as_array_mut()) {
            arr.retain(|e| !is_ours(e));
        }
    }
    let empty: Vec<String> = hooks.iter()
        .filter(|(_, v)| v.as_array().map_or(false, |a| a.is_empty()))
        .map(|(k, _)| k.clone()).collect();
    for k in empty { hooks.remove(&k); }
    if hooks.is_empty() { obj.remove("hooks"); }
}

/// Connection status of our hook, judged by the PermissionRequest (load-bearing) event.
pub fn status(settings: &Value, hook_exe: &str) -> HookStatus {
    match our_command_path(&settings["hooks"]["PermissionRequest"]) {
        None => HookStatus::NotSetUp,
        Some(path) if norm(&path) == norm(hook_exe) => HookStatus::Connected,
        Some(_) => HookStatus::StalePath,
    }
}

/// Codex stores the command as a shell string with `--provider codex`, so status is based on
/// whether that command still contains the normalized current executable path.
pub fn status_codex(settings: &Value, hook_exe: &str) -> HookStatus {
    match our_command_path(&settings["hooks"]["PermissionRequest"]) {
        None => HookStatus::NotSetUp,
        Some(command) if norm(&command).contains(&norm(hook_exe)) => HookStatus::Connected,
        Some(_) => HookStatus::StalePath,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const EXE: &str = r"C:\Users\me\Git Repos\Mouse Alerts\target\release\mouse-alerts-hook.exe";

    #[test]
    fn register_from_empty_builds_both_events() {
        let mut s = json!({});
        register(&mut s, EXE);
        let pr = &s["hooks"]["PermissionRequest"][0];
        assert_eq!(pr["matcher"], PERMISSION_MATCHER);
        assert_eq!(pr["hooks"][0]["type"], "command");
        assert_eq!(pr["hooks"][0]["command"], EXE);
        assert_eq!(pr["hooks"][0]["args"], json!([]));
        // Stop has NO matcher.
        let stop = &s["hooks"]["Stop"][0];
        assert!(stop.get("matcher").is_none());
        assert_eq!(stop["hooks"][0]["command"], EXE);
    }

    #[test]
    fn register_is_idempotent() {
        let mut s = json!({});
        register(&mut s, EXE);
        register(&mut s, EXE);
        assert_eq!(s["hooks"]["PermissionRequest"].as_array().unwrap().len(), 1);
        assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn an_older_setup_gets_the_new_hooks_and_loses_them_all_again() {
        for connect in [register, register_codex] {
            let mut s = json!({ "hooks": { "PreToolUse": [{ "hooks": [{ "type": "command", "command": "mine.exe" }] }] } });
            assert!(!connect(&mut s, EXE));
            assert!(connect(&mut s, EXE)); // nothing new the second time, so Codex doesn't ask to trust it again
            assert_eq!(s["hooks"]["PreToolUse"][1]["hooks"][0]["timeout"], TURN_TIMEOUT);
            assert_eq!(s["hooks"]["SessionStart"].as_array().unwrap().len(), 1);
            remove(&mut s);
            assert_eq!(s, json!({ "hooks": { "PreToolUse": [{ "hooks": [{ "type": "command", "command": "mine.exe" }] }] } }));
        }
    }

    #[test]
    fn newer_hooks_come_on_top_and_go_with_the_others() {
        let mut s = json!({});
        assert!(register_newer(&mut s, EXE)); // not connected
        register(&mut s, EXE);
        assert!(!register_newer(&mut s, EXE) && register_newer(&mut s, EXE));
        assert_eq!(s["hooks"]["Elicitation"][0]["hooks"][0]["timeout"], APPROVAL_TIMEOUT);
        remove(&mut s);
        assert_eq!(s, json!({}));
        assert_eq!(version_of("2.1.358 (Claude Code)\n"), Some([2, 1, 358]));
        assert!(version_of("2.1.99 (Claude Code)").unwrap() < TAKES_UNKNOWN_HOOKS && version_of("what?").is_none());
    }

    #[test]
    fn codex_register_uses_shell_form_and_is_idempotent() {
        let mut s = json!({});
        register_codex(&mut s, EXE);
        register_codex(&mut s, EXE);
        let pr = &s["hooks"]["PermissionRequest"];
        assert_eq!(pr.as_array().unwrap().len(), 1);
        assert_eq!(pr[0]["matcher"], CODEX_PERMISSION_MATCHER);
        assert!(pr[0]["hooks"][0]["command"].as_str().unwrap().contains("--provider codex"));
        let real = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert!(!codex_command_obj(&real)["commandWindows"].as_str().unwrap().contains('"'));
        assert!(pr[0]["hooks"][0].get("args").is_none());
        assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert_eq!(status_codex(&s, EXE), HookStatus::Connected);
    }

    #[test]
    fn register_preserves_existing_user_hooks_and_keys() {
        let mut s = json!({
            "model": "sonnet",
            "hooks": { "PermissionRequest": [
                { "matcher": "Read", "hooks": [{ "type": "command", "command": "other-tool.exe" }] }
            ]}
        });
        register(&mut s, EXE);
        let pr = s["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!(pr.len(), 2); // user's + ours
        assert_eq!(s["model"], "sonnet"); // untouched
        assert!(pr.iter().any(|e| e["hooks"][0]["command"] == "other-tool.exe"));
    }

    #[test]
    fn register_updates_a_stale_entry_in_place() {
        let mut s = json!({ "hooks": { "PermissionRequest": [
            { "matcher": "old", "hooks": [{ "type": "command", "command": r"D:\old\mouse-alerts-hook.exe", "args": [] }] }
        ]}});
        register(&mut s, EXE);
        let pr = s["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!(pr.len(), 1); // updated, not appended
        assert_eq!(pr[0]["hooks"][0]["command"], EXE);
        assert_eq!(pr[0]["matcher"], PERMISSION_MATCHER);
    }

    #[test]
    fn remove_strips_only_ours() {
        let mut s = json!({ "hooks": {
            "PermissionRequest": [
                { "matcher": "Read", "hooks": [{ "type": "command", "command": "other-tool.exe" }] },
                { "matcher": PERMISSION_MATCHER, "hooks": [{ "type": "command", "command": EXE, "args": [] }] }
            ],
            "Stop": [ { "hooks": [{ "type": "command", "command": EXE, "args": [] }] } ]
        }});
        remove(&mut s);
        let pr = s["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!(pr.len(), 1);
        assert_eq!(pr[0]["hooks"][0]["command"], "other-tool.exe");
        // Stop had only ours → pruned to absent.
        assert!(s["hooks"].get("Stop").is_none());
    }

    #[test]
    fn remove_prunes_empty_hooks_object() {
        let mut s = json!({ "hooks": {
            "PermissionRequest": [ { "matcher": PERMISSION_MATCHER, "hooks": [{ "type": "command", "command": EXE, "args": [] }] } ],
            "Stop": [ { "hooks": [{ "type": "command", "command": EXE, "args": [] }] } ]
        }});
        remove(&mut s);
        assert!(s.get("hooks").is_none()); // everything was ours → hooks pruned
    }

    #[test]
    fn status_reports_states() {
        assert_eq!(status(&json!({}), EXE), HookStatus::NotSetUp);
        let mut s = json!({});
        register(&mut s, EXE);
        assert_eq!(status(&s, EXE), HookStatus::Connected);
        // Different path → stale.
        assert_eq!(status(&s, r"D:\elsewhere\mouse-alerts-hook.exe"), HookStatus::StalePath);
    }

    #[test]
    fn status_normalizes_case_and_separators() {
        let mut s = json!({});
        register(&mut s, r"C:\X\mouse-alerts-hook.exe");
        assert_eq!(status(&s, "c:/x/mouse-alerts-hook.exe"), HookStatus::Connected);
    }

    #[test]
    fn status_matches_a_quoted_manual_path() {
        // The old manual setup wraps the path in literal double-quotes (no args:[]) to survive
        // spaces — same location as the exec-form path, so it must read Connected, not StalePath.
        let s = json!({ "hooks": { "PermissionRequest": [
            { "matcher": PERMISSION_MATCHER, "hooks": [{ "type": "command",
              "command": "\"C:\\Users\\me\\Git Repos\\Mouse Alerts\\target\\release\\mouse-alerts-hook.exe\"" }] }
        ]}});
        assert_eq!(status(&s, r"C:\Users\me\Git Repos\Mouse Alerts\target\release\mouse-alerts-hook.exe"), HookStatus::Connected);
    }

    #[test]
    fn malformed_settings_are_treated_as_empty() {
        assert_eq!(status(&json!("not an object"), EXE), HookStatus::NotSetUp);
        let mut s = json!("garbage");
        register(&mut s, EXE); // resets to an object, no panic
        assert_eq!(s["hooks"]["PermissionRequest"][0]["hooks"][0]["command"], EXE);
    }

    #[test]
    fn status_str_mapping() {
        assert_eq!(hook_status_str(HookStatus::NotSetUp), "notSetUp");
        assert_eq!(hook_status_str(HookStatus::Connected), "connected");
        assert_eq!(hook_status_str(HookStatus::StalePath), "stalePath");
    }
}
