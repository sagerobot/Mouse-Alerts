# Claude Code Hook Auto-Setup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One-click register/remove of the Mouse Alerts Claude Code hook from the tray panel, replacing the manual `~/.claude/settings.json` edit, with a live connection-status indicator.

**Architecture:** Pure `serde_json::Value` functions (`hook_setup.rs`) do all the register/remove/status logic and carry the tests; thin Tauri commands in `settings_window.rs` do the file I/O (read, back up to `.bak`, write); the General drawer renders a status line + Set up/Remove button from a small pure TS builder.

**Tech Stack:** Rust (Tauri v2, `serde_json`, `dirs`), vanilla TypeScript + Vitest.

## Global Constraints

- **Windows-only.** `cargo test`/`cargo build` for compile + unit tests only; frontend from `app/`: `npx vitest run`, `npx tsc --noEmit`.
- **`~/.claude/settings.json` is plain JSON** (not JSONC). Located at `dirs::home_dir()/".claude"/"settings.json"`.
- **Exact hook shape (verbatim):** each hook command object is `{ "type": "command", "command": "<hook exe path>", "args": [] }`. The `"args": []` is REQUIRED (exec-form; without it a spaced/backslashed path is mangled by Git Bash → hook exits 127). `PermissionRequest` carries `"matcher": "Bash|PowerShell|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion"`; `Stop` has NO matcher.
- **Idempotency marker:** an entry is "ours" iff any of its `hooks[].command` contains the substring `mouse-alerts-hook`. Register upserts (never duplicates); remove strips only ours.
- **Never clobber** the user's other hooks or settings keys — merge semantics only.
- **Always back up** `settings.json` to `settings.json.bak` before writing.
- **Hook exe path:** sibling of the daemon exe — `std::env::current_exe().parent()/"mouse-alerts-hook.exe"`; if absent, status is `noHook` and no write happens.
- **Status strings (frontend contract):** `"notSetUp" | "connected" | "stalePath" | "noHook"`.
- **No `classify::Config` change** (this edits Claude Code's settings, not our config).

---

## File Structure

- `app/src-tauri/src/hook_setup.rs` *(new)* — pure `register`/`remove`/`status` + `HookStatus` + consts + status-string mapping. Carries the unit tests.
- `app/src-tauri/src/settings_window.rs` — `get_hook_status`/`setup_hook`/`remove_hook` commands + path/IO helpers.
- `app/src-tauri/src/lib.rs` — `mod hook_setup;` + register the 3 commands.
- `app/src/hook-setup.ts` *(new)* + `hook-setup.test.ts` *(new)* — pure status→UI builder.
- `app/src/settings-ui.ts` / `settings.ts` / `settings.css` — General-drawer mount, wiring, styles.
- `docs/INSTALL.md` — note the one-click setup as the recommended path.

---

## Task 1: Pure hook_setup logic (`hook_setup.rs`)

**Files:**
- Create: `app/src-tauri/src/hook_setup.rs`
- Modify: `app/src-tauri/src/lib.rs` (add `mod hook_setup;` by the other `mod` lines)
- Test: inline `#[cfg(test)]` in `hook_setup.rs`

**Interfaces:**
- Produces: `pub const HOOK_MARKER: &str`, `pub const PERMISSION_MATCHER: &str`; `pub enum HookStatus { NotSetUp, Connected, StalePath }`; `pub fn register(settings: &mut Value, hook_exe: &str)`; `pub fn remove(settings: &mut Value)`; `pub fn status(settings: &Value, hook_exe: &str) -> HookStatus`; `pub fn hook_status_str(s: HookStatus) -> &'static str`.

- [ ] **Step 1: Write the failing tests**

Create `app/src-tauri/src/hook_setup.rs` with the tests first (module body added in Step 3):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const EXE: &str = r"C:\Users\sager\Git Repos\Mouse Alerts\target\release\mouse-alerts-hook.exe";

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
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p app hook_setup`
Expected: FAIL to compile (module body/functions don't exist).

- [ ] **Step 3: Implement the module (above the test module)**

Prepend to `app/src-tauri/src/hook_setup.rs`:

```rust
//! One-click Claude Code hook setup: pure functions to register/remove/inspect the
//! Mouse Alerts hook in `~/.claude/settings.json`. No filesystem here — callers pass the
//! parsed JSON and the hook exe path; the Tauri commands in settings_window.rs do the I/O.

use serde_json::{json, Value};

/// Substring identifying OUR hook entries (so register is idempotent and remove only strips
/// ours, never the user's other hooks).
pub const HOOK_MARKER: &str = "mouse-alerts-hook";

/// The PermissionRequest matcher — every tool that should pop an alert. Keep in sync with
/// docs/INSTALL.md. `PowerShell` is required (a separate tool from `Bash` in this harness).
pub const PERMISSION_MATCHER: &str =
    "Bash|PowerShell|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookStatus {
    NotSetUp,
    Connected,
    StalePath,
}

pub fn hook_status_str(s: HookStatus) -> &'static str {
    match s {
        HookStatus::NotSetUp => "notSetUp",
        HookStatus::Connected => "connected",
        HookStatus::StalePath => "stalePath",
    }
}

/// A single hook command object with the mandatory `args:[]` (exec-form).
fn command_obj(hook_exe: &str) -> Value {
    json!({ "type": "command", "command": hook_exe, "args": [] })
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

/// Normalize a Windows path for comparison: lowercase + forward slashes.
fn norm(p: &str) -> String { p.to_lowercase().replace('\\', "/") }

/// Ensure `hooks[event]` is an array containing exactly one of OUR entries (= `ours`),
/// replacing an existing one in place or appending; non-ours entries are untouched.
fn upsert_event(hooks: &mut Value, event: &str, ours: Value) {
    let arr = hooks.as_object_mut().unwrap().entry(event).or_insert_with(|| json!([]));
    if !arr.is_array() { *arr = json!([]); }
    let arr = arr.as_array_mut().unwrap();
    if let Some(slot) = arr.iter_mut().find(|e| is_ours(e)) {
        *slot = ours;
    } else {
        arr.push(ours);
    }
}

/// Register (or update) our two hook entries, merging into any existing settings.
pub fn register(settings: &mut Value, hook_exe: &str) {
    if !settings.is_object() { *settings = json!({}); }
    let hooks = settings.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() { *hooks = json!({}); }
    upsert_event(hooks, "PermissionRequest",
        json!({ "matcher": PERMISSION_MATCHER, "hooks": [command_obj(hook_exe)] }));
    upsert_event(hooks, "Stop",
        json!({ "hooks": [command_obj(hook_exe)] }));
}

/// Remove only our entries; prune now-empty event arrays and an empty `hooks` object.
pub fn remove(settings: &mut Value) {
    let Some(obj) = settings.as_object_mut() else { return };
    let Some(hooks) = obj.get_mut("hooks").and_then(|h| h.as_object_mut()) else { return };
    for event in ["PermissionRequest", "Stop"] {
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
```

Add `mod hook_setup;` to `app/src-tauri/src/lib.rs` alongside the other `mod` declarations.

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p app hook_setup`
Expected: PASS (all listed tests).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/hook_setup.rs app/src-tauri/src/lib.rs
git commit -m "feat(hook-setup): pure register/remove/status for settings.json"
```

---

## Task 2: Tauri commands + file I/O (`settings_window.rs`, `lib.rs`)

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (commands + helpers)
- Modify: `app/src-tauri/src/lib.rs` (register 3 commands in `generate_handler!`)

**Interfaces:**
- Consumes: `hook_setup::{register, remove, status, hook_status_str}` (Task 1).
- Produces: commands `get_hook_status() -> String`, `setup_hook() -> Result<String, String>`, `remove_hook() -> Result<String, String>`.

- [ ] **Step 1: Implement the helpers + commands**

Add to `app/src-tauri/src/settings_window.rs` (near the other `#[tauri::command]`s; add `use crate::hook_setup;` at the top of the file):

```rust
/// The Mouse Alerts hook exe, expected next to the running daemon. `None` if not present.
fn hook_exe_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sib = exe.parent()?.join("mouse-alerts-hook.exe");
    if sib.exists() { Some(sib) } else { None }
}

fn settings_json_path() -> Option<std::path::PathBuf> {
    Some(dirs::home_dir()?.join(".claude").join("settings.json"))
}

/// Read + parse ~/.claude/settings.json; absent/unparseable → empty object.
fn read_claude_settings() -> serde_json::Value {
    settings_json_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

/// Read, back up to `.bak`, apply `f`, write back pretty-printed. Creates ~/.claude if needed.
fn write_claude_settings_with(f: impl FnOnce(&mut serde_json::Value)) -> Result<(), String> {
    let path = settings_json_path().ok_or("Could not locate ~/.claude/settings.json")?;
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("json.bak"));
    }
    let mut settings = read_claude_settings();
    f(&mut settings);
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_hook_status() -> String {
    match hook_exe_path() {
        None => "noHook".to_string(),
        Some(exe) => hook_setup::hook_status_str(
            hook_setup::status(&read_claude_settings(), &exe.to_string_lossy())
        ).to_string(),
    }
}

#[tauri::command]
pub fn setup_hook() -> Result<String, String> {
    let exe = hook_exe_path().ok_or("Hook binary (mouse-alerts-hook.exe) not found next to the app.")?;
    let exe = exe.to_string_lossy().to_string();
    write_claude_settings_with(|s| hook_setup::register(s, &exe))?;
    Ok(get_hook_status())
}

#[tauri::command]
pub fn remove_hook() -> Result<String, String> {
    write_claude_settings_with(hook_setup::remove)?;
    Ok(get_hook_status())
}
```

- [ ] **Step 2: Register the commands**

In `app/src-tauri/src/lib.rs`, add to the `tauri::generate_handler![ ... ]` list:

```rust
            settings_window::get_hook_status,
            settings_window::setup_hook,
            settings_window::remove_hook,
```

- [ ] **Step 3: Verify it compiles + existing tests pass**

Run: `cargo build -p app && cargo test -p app`
Expected: compiles; all tests pass (Task 1's `hook_setup` tests included; no new automated tests here — these are thin I/O wrappers verified in the Task 5 manual smoke).

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs
git commit -m "feat(hook-setup): get_hook_status/setup_hook/remove_hook commands"
```

---

## Task 3: Frontend status→UI builder (`hook-setup.ts`)

**Files:**
- Create: `app/src/hook-setup.ts`
- Test: `app/src/hook-setup.test.ts`

**Interfaces:**
- Produces: `export type HookStatus = "notSetUp" | "connected" | "stalePath" | "noHook"`; `export function buildHookSetup(status: HookStatus, justChanged?: boolean): HTMLElement`.

- [ ] **Step 1: Write the failing tests**

Create `app/src/hook-setup.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { buildHookSetup } from "./hook-setup";

describe("buildHookSetup", () => {
  it("offers Set up when not set up", () => {
    const el = buildHookSetup("notSetUp");
    expect(el.textContent).toMatch(/not set up/i);
    expect(el.querySelector('[data-action="setup_hook"]')).not.toBeNull();
    expect(el.querySelector('[data-action="remove_hook"]')).toBeNull();
  });

  it("offers Remove when connected", () => {
    const el = buildHookSetup("connected");
    expect(el.textContent).toMatch(/connected/i);
    expect(el.querySelector('[data-action="remove_hook"]')).not.toBeNull();
    expect(el.querySelector('[data-action="setup_hook"]')).toBeNull();
  });

  it("offers Set up (re-link) when the path is stale", () => {
    const el = buildHookSetup("stalePath");
    expect(el.textContent).toMatch(/re-link|needs/i);
    expect(el.querySelector('[data-action="setup_hook"]')).not.toBeNull();
  });

  it("disables the button and explains when the hook exe is missing", () => {
    const el = buildHookSetup("noHook");
    expect(el.textContent).toMatch(/not found/i);
    expect(el.querySelector("[data-action]")).toBeNull();
  });

  it("shows the restart note after a change", () => {
    const el = buildHookSetup("connected", true);
    expect(el.textContent).toMatch(/restart/i);
  });
});
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd app && npx vitest run src/hook-setup.test.ts`
Expected: FAIL (cannot resolve `./hook-setup`).

- [ ] **Step 3: Implement `hook-setup.ts`**

Create `app/src/hook-setup.ts`:

```ts
// Pure builder for the General-drawer "Claude Code hook" status + button. Buttons carry
// data-action (setup_hook / remove_hook); settings.ts binds them. No IO here.

export type HookStatus = "notSetUp" | "connected" | "stalePath" | "noHook";

const STATUS_TEXT: Record<HookStatus, string> = {
  connected: "Connected ✓",
  notSetUp: "Not set up",
  stalePath: "Needs re-link",
  noHook: "Hook file not found",
};

export function buildHookSetup(status: HookStatus, justChanged: boolean = false): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-hook";
  wrap.dataset.status = status;

  const line = `<div class="sp-hook-status">Claude Code hook: <span class="sp-hook-state">${STATUS_TEXT[status]}</span></div>`;

  let control = "";
  if (status === "connected") {
    control = `<button class="sp-action" data-action="remove_hook">Remove integration</button>`;
  } else if (status === "notSetUp" || status === "stalePath") {
    control = `<button class="sp-action" data-action="setup_hook">Set up Claude Code integration</button>`;
  } else {
    // noHook: no button; explain.
    control = `<div class="sp-hook-note">mouse-alerts-hook.exe wasn't found next to the app — rebuild the hook.</div>`;
  }

  const note = justChanged ? `<div class="sp-hook-note">Restart your Claude Code sessions to apply.</div>` : "";

  wrap.innerHTML = line + control + note;
  return wrap;
}
```

- [ ] **Step 4: Run to verify they pass**

Run: `cd app && npx vitest run src/hook-setup.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/hook-setup.ts app/src/hook-setup.test.ts
git commit -m "feat(hook-setup): status->UI builder for the panel"
```

---

## Task 4: Wire into the General drawer (`settings-ui.ts`, `settings.ts`, `settings.css`, docs)

**Files:**
- Modify: `app/src/settings-ui.ts` (General-drawer mount + tip)
- Modify: `app/src/settings.ts` (load status, render, actions)
- Modify: `app/src/settings.css` (status styles)
- Modify: `docs/INSTALL.md` (note the one-click path)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `buildHookSetup` (Task 3); commands `get_hook_status`/`setup_hook`/`remove_hook` (Task 2).

- [ ] **Step 1: Write the failing test**

In `app/src/settings-ui.test.ts`, add:

```ts
describe("Claude Code hook setup", () => {
  it("has a hook-setup mount point in the General drawer", () => {
    const panel = buildPanel();
    expect(panel.querySelector("[data-hook-mount]")).not.toBeNull();
  });
});
```

- [ ] **Step 2: Run to verify it fails**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL (no `data-hook-mount`).

- [ ] **Step 3: Implement**

In `app/src/settings-ui.ts`, add a tip and the mount point at the TOP of the **General** drawer body (before "Launch at login"):

```ts
  hookSetup: "Register Mouse Alerts with Claude Code (writes the hook into ~/.claude/settings.json) so alerts fire. One click instead of editing JSON. Restart Claude Code sessions after changing this.",
```
```ts
  { name: "General", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Claude Code integration${info(TIPS.hookSetup)}</span><div data-hook-mount></div></div>` +
      row("Launch at login", toggle("launch_at_login"), TIPS.launch) +
      row("Advanced patterns", `<button class="sp-action" data-action="open_config">Edit config…</button>`, TIPS.patterns),
  },
```

In `app/src/settings.ts`, add the import and wiring. Import at top:

```ts
import { buildHookSetup, type HookStatus } from "./hook-setup";
```

After the panel is built and mounted, add the hook-setup load + render:

```ts
// ---- Claude Code hook setup (General drawer) ----
const hookMount = panel.querySelector<HTMLElement>("[data-hook-mount]")!;
function renderHook(status: HookStatus, justChanged = false) {
  hookMount.replaceChildren(buildHookSetup(status, justChanged));
}
invoke<HookStatus>("get_hook_status").then((s) => renderHook(s)).catch(() => renderHook("noHook"));
```

In the delegated click handler's `data-action` chain (where `open_config` etc. are handled), add:

```ts
  else if (action === "setup_hook") {
    try { const s = await invoke<HookStatus>("setup_hook"); renderHook(s, true); }
    catch (e) { renderHook("noHook"); console.error(e); }
  } else if (action === "remove_hook") {
    try { const s = await invoke<HookStatus>("remove_hook"); renderHook(s, true); }
    catch (e) { console.error(e); }
  }
```

In `app/src/settings.css`, append:

```css
.sp-hook { display: flex; flex-direction: column; gap: 6px; margin-top: 4px; }
.sp-hook-status { font-size: 0.9em; opacity: 0.9; }
.sp-hook[data-status="connected"] .sp-hook-state { color: #a6e3a1; }
.sp-hook[data-status="notSetUp"] .sp-hook-state,
.sp-hook[data-status="stalePath"] .sp-hook-state { color: #fab387; }
.sp-hook[data-status="noHook"] .sp-hook-state { opacity: 0.7; }
.sp-hook-note { font-size: 0.8em; opacity: 0.75; }
```

In `docs/INSTALL.md`, under the hook-registration section, add a short note near the top of step 2:

```markdown
> **Easiest:** left-click the tray icon → **General** → **Set up Claude Code
> integration**. That writes the hook block below into `~/.claude/settings.json`
> for you (backing up the old file to `settings.json.bak`). The manual steps below
> are the fallback / reference. Restart your Claude Code sessions afterward.
```

- [ ] **Step 4: Run to verify + typecheck**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: all suites PASS (incl. the new mount-point test + `hook-setup.test.ts`); tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings.ts app/src/settings.css app/src/settings-ui.test.ts docs/INSTALL.md
git commit -m "feat(hook-setup): General-drawer status + Set up/Remove button"
```

---

## Task 5: Full verification pass

**Files:** none (verification only).

- [ ] **Step 1: Rust — whole workspace**

Run: `cargo test`
Expected: PASS (incl. `hook_setup` unit tests).

- [ ] **Step 2: Frontend — typecheck + tests**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: no type errors; all suites PASS.

- [ ] **Step 3: Manual smoke (real settings.json)**

Rebuild + relaunch the daemon (`Get-Process app | Stop-Process -Force`; `cd app && npx tauri build --no-bundle`; `Start-Process target\release\app.exe`). Then in the tray panel → **General**:
- If already registered, click **Remove integration** → confirm the Mouse Alerts block is gone from `~/.claude/settings.json`, other keys intact, and `settings.json.bak` exists.
- Click **Set up Claude Code integration** → confirm the `PermissionRequest` (with the full matcher + `"args": []`) and `Stop` blocks are written pointing at the current `target\release\mouse-alerts-hook.exe`, status shows **Connected ✓**, and the restart note appears.
- Start a NEW Claude Code session, trigger a tool → an alert fires. (Hook changes only apply to new/resumed sessions — this is the acceptance gate.)

- [ ] **Step 4: Commit any doc tweaks (if needed)**

```bash
git add -A
git commit -m "chore(hook-setup): verification pass"
```

---

## Self-Review Notes

- **Spec coverage:** §1 pure functions (register/remove/status + consts + status-str) → Task 1; §2 commands + path/IO helpers + backup → Task 2; §3 panel status line + Set up/Remove button + restart note → Tasks 3 (builder) + 4 (wiring); §4 path resolution / stale / noHook → Tasks 1 (status) + 2 (`hook_exe_path`); §5 testing → per-task + Task 5; docs note → Task 4. Out-of-scope installer packaging is intentionally excluded.
- **Type consistency:** `HookStatus` Rust enum (Task 1) ↔ its string form via `hook_status_str` (`"notSetUp"|"connected"|"stalePath"`), plus command-level `"noHook"` (Task 2) ↔ the TS `HookStatus` union `"notSetUp"|"connected"|"stalePath"|"noHook"` (Task 3) consumed by `buildHookSetup` and `settings.ts` (Task 4). `data-action` names `setup_hook`/`remove_hook` match between the builder (Task 3) and the command handlers (Tasks 2, 4). `HOOK_MARKER`/`PERMISSION_MATCHER` consts single-sourced in Task 1.
- **Placeholder scan:** no TBD/TODO; every code step shows concrete code; the exact hook JSON shape (`args:[]`, matcher) is spelled out.
- **No-automated-test note:** Task 2's commands are thin filesystem I/O (read/backup/write) around Task 1's tested logic; they're compile-checked + covered by the Task 5 manual smoke, not unit tests (the fixed `~/.claude` path isn't injectable) — called out so it isn't mistaken for a coverage gap.
