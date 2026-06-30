# Quick Replies Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a mouse-driven (default MB5) context-aware quick-reply palette that types a canned response + Enter into VS Code's terminal for replying to Claude Code, without touching the keyboard.

**Architecture:** A low-level global mouse hook (`WH_MOUSE_LL`) in the daemon swallows the configured side button while VS Code is foreground, captures the focused window handle, and shows a small palette window at the cursor. The palette's contents come from a pure rule engine in `classify` that matches Claude's last message (cached from the `Stop` hook) against user-defined trigger rules, falling back to a Default set. Clicking a response restores focus to the captured window and synthesizes the text + Enter via `SendInput`. Rules are edited in a new "Quick Replies" drawer in the tray panel.

**Tech Stack:** Rust (Cargo workspace: `protocol`, `classify`, `foreground`, `server`, `hook`), Tauri v2 (`app/src-tauri`), TypeScript + Vite + Vitest (`app/src`), Win32 via the `windows` crate 0.58.

## Global Constraints

- Windows-only. Default shell is PowerShell 5.1; keep any `.ps1` ASCII-only.
- Build the daemon with the Tauri CLI, never plain cargo: `cd app && npx tauri build --no-bundle`. Stop the running daemon first (`Get-Process app | Stop-Process -Force`) — it locks `target/release/app.exe`. Relaunch with `Start-Process "target\release\app.exe"`.
- The `hook` crate is plain cargo: `cargo build --release -p hook`.
- Config-key casing: **snake_case** in `config.toml` / `set_setting`; **camelCase** in `get_settings` JSON / the frontend. Nested command payload fields (e.g. quick-reply rules) are pure serde → **snake_case** on the wire.
- One alert/box at a time; the daemon never auto-decides. Best-effort native actions: any WinRT/Win32 failure does nothing.
- Tests: `cargo test` (repo root) for Rust; `cd app && npx vitest run` for frontend; `cd app && npx tsc --noEmit` to typecheck.
- `windows` crate version is **0.58** (match `crates/foreground/Cargo.toml`). Mirror existing handle idioms (`HWND(ptr as *mut core::ffi::c_void)`).

---

### Task 1: Add `last_message` to the wire protocol

**Files:**
- Modify: `crates/protocol/src/lib.rs:17-25` (the `Request` struct)
- Test: `crates/protocol/src/lib.rs` (existing `#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `protocol::Request` gains `pub last_message: String` (defaults to `""` when absent from a frame, so existing senders still deserialize).

- [ ] **Step 1: Write the failing test**

Add to `crates/protocol/src/lib.rs` tests module:

```rust
    #[test]
    fn request_defaults_last_message_when_absent() {
        // A frame written without `last_message` (older hook) still parses.
        let json = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert_eq!(back.last_message, "");
    }

    #[test]
    fn request_round_trips_last_message() {
        let mut req = Request {
            kind: RequestKind::Notification, project: "p".into(), project_dir: "d".into(),
            tool: String::new(), summary: "s".into(), detail: String::new(),
            last_message: "Pick option 1. Subagent-Driven".into(),
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &req).unwrap();
        let back: Request = read_frame(&mut Cursor::new(buf)).unwrap();
        req.last_message = "Pick option 1. Subagent-Driven".into();
        assert_eq!(back, req);
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p protocol`
Expected: FAIL — `Request` has no field `last_message`, and the existing `request_round_trips_through_a_frame` test (which builds a `Request` literal) also fails to compile.

- [ ] **Step 3: Add the field**

In `crates/protocol/src/lib.rs`, modify the `Request` struct:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub kind: RequestKind,
    pub project: String,
    pub project_dir: String,
    pub tool: String,
    pub summary: String,
    pub detail: String,
    /// Claude's last assistant message (populated by the Stop hook; empty otherwise).
    /// `#[serde(default)]` so frames written before this field still deserialize.
    #[serde(default)]
    pub last_message: String,
}
```

Then fix the existing `request_round_trips_through_a_frame` test literal by adding `last_message: String::new(),` to its `Request { ... }`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p protocol`
Expected: PASS (all protocol tests).

- [ ] **Step 5: Commit**

```bash
git add crates/protocol/src/lib.rs
git commit -m "feat(protocol): add last_message field to Request"
```

---

### Task 2: Quick-reply config + matching engine

**Files:**
- Modify: `crates/classify/src/lib.rs` (add structs near `Config`, add `resolve_quick_replies`, wire into `Config`)
- Test: `crates/classify/src/lib.rs` (existing tests module)

**Interfaces:**
- Produces:
  - `classify::QuickReplyRule { pub when_contains: String, pub responses: Vec<String> }` — derives `Debug, Clone, PartialEq, Eq, Serialize, Deserialize`.
  - `classify::QuickReplyConfig { pub enabled: bool, pub button: String, pub default: Vec<String>, pub rule: Vec<QuickReplyRule> }` — derives `Debug, Clone, PartialEq, Serialize, Deserialize`.
  - `classify::Config.quick_reply: QuickReplyConfig` (defaults applied via `#[serde(default)]`).
  - `classify::resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String>` — case-insensitive substring match; union of matching rules' responses (de-duped, rule order); falls back to `qr.default` when nothing matches.
- Consumes: nothing.

- [ ] **Step 1: Write the failing tests**

Add to `crates/classify/src/lib.rs` tests module:

```rust
    fn qr() -> QuickReplyConfig {
        QuickReplyConfig {
            enabled: true,
            button: "mb5".into(),
            default: vec!["sounds good".into(), "approved".into()],
            rule: vec![QuickReplyRule {
                when_contains: "Subagent-Driven".into(),
                responses: vec!["1. Subagent".into()],
            }],
        }
    }

    #[test]
    fn resolve_falls_back_to_default_when_no_rule_matches() {
        assert_eq!(
            resolve_quick_replies("Here is a plain message", &qr()),
            vec!["sounds good".to_string(), "approved".to_string()]
        );
    }

    #[test]
    fn resolve_matches_rule_case_insensitively() {
        assert_eq!(
            resolve_quick_replies("Choose: 1. subagent-driven development", &qr()),
            vec!["1. Subagent".to_string()]
        );
    }

    #[test]
    fn resolve_unions_and_dedups_multiple_matching_rules() {
        let mut q = qr();
        q.rule.push(QuickReplyRule { when_contains: "development".into(), responses: vec!["1. Subagent".into(), "yes".into()] });
        // "Subagent-Driven development" matches both rules; "1. Subagent" appears once.
        assert_eq!(
            resolve_quick_replies("Subagent-Driven development", &q),
            vec!["1. Subagent".to_string(), "yes".to_string()]
        );
    }

    #[test]
    fn quick_reply_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.enabled, true);
        assert_eq!(c.quick_reply.button, "mb5");
        assert_eq!(c.quick_reply.default, vec!["sounds good".to_string(), "approved".to_string()]);
        // Absent from toml → defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.enabled, true);
        // Round trip a custom rule.
        let mut c2 = Config::default();
        c2.quick_reply.rule = vec![QuickReplyRule { when_contains: "X".into(), responses: vec!["y".into()] }];
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert_eq!(back.quick_reply.rule.len(), 1);
        assert_eq!(back.quick_reply.rule[0].when_contains, "X");
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p classify`
Expected: FAIL — `QuickReplyConfig`, `QuickReplyRule`, `resolve_quick_replies`, and `Config.quick_reply` do not exist.

- [ ] **Step 3: Implement the types, defaults, and matcher**

In `crates/classify/src/lib.rs`, add after the `Config` struct's closing brace (before `fn default_suppress_in_vscode`):

```rust
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct QuickReplyRule {
    /// Case-insensitive substring to look for in Claude's last message.
    pub when_contains: String,
    /// Responses to surface when `when_contains` matches.
    pub responses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct QuickReplyConfig {
    #[serde(default = "default_qr_enabled")]
    pub enabled: bool,
    /// Which mouse side button triggers the palette: "mb4" or "mb5".
    #[serde(default = "default_qr_button")]
    pub button: String,
    /// Shown when no rule matches.
    #[serde(default = "default_qr_default")]
    pub default: Vec<String>,
    /// Trigger rules. (toml key is `[[quick_reply.rule]]`.)
    #[serde(default)]
    pub rule: Vec<QuickReplyRule>,
}

fn default_qr_enabled() -> bool { true }
fn default_qr_button() -> String { "mb5".to_string() }
fn default_qr_default() -> Vec<String> {
    vec!["sounds good".to_string(), "approved".to_string()]
}

impl Default for QuickReplyConfig {
    fn default() -> Self {
        Self {
            enabled: default_qr_enabled(),
            button: default_qr_button(),
            default: default_qr_default(),
            rule: Vec::new(),
        }
    }
}

/// Resolve which responses to show. Every rule whose `when_contains` is a case-insensitive
/// substring of `last_message` contributes its `responses` (unioned in rule order, de-duped).
/// If no rule matches, returns `qr.default`.
pub fn resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String> {
    let hay = last_message.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for rule in &qr.rule {
        if !rule.when_contains.is_empty() && hay.contains(&rule.when_contains.to_lowercase()) {
            for r in &rule.responses {
                if !out.contains(r) {
                    out.push(r.clone());
                }
            }
        }
    }
    if out.is_empty() { qr.default.clone() } else { out }
}
```

Add the field to `Config` (after `keep_spotify_playing`):

```rust
    #[serde(default)]
    pub quick_reply: QuickReplyConfig,
```

Add to the `impl Default for Config` initializer (after `keep_spotify_playing: default_keep_spotify_playing(),`):

```rust
            quick_reply: QuickReplyConfig::default(),
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p classify`
Expected: PASS (all classify tests).

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(classify): quick-reply config types + rule matching engine"
```

---

### Task 3: Hook populates Claude's last message on Stop

**Files:**
- Modify: `crates/hook/src/main.rs` (`stop_notification`, add `extract_last_assistant_message`, add `read_last_message`)
- Test: `crates/hook/src/main.rs` (existing tests module)

**Interfaces:**
- Consumes: `protocol::Request.last_message` (Task 1).
- Produces:
  - `fn extract_last_assistant_message(jsonl: &str) -> Option<String>` — pure; given a Claude Code transcript (JSONL, one event per line), returns the text of the last `type:"assistant"` message's text content, or `None`.
  - `stop_notification` sets `last_message` (from the payload's `last_assistant_message`, else from `transcript_path`).

- [ ] **Step 1: Write the failing tests**

Add to `crates/hook/src/main.rs` tests module:

```rust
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
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p hook`
Expected: FAIL — `extract_last_assistant_message` undefined; `stop_notification` does not set `last_message`.

- [ ] **Step 3: Implement the extractor and wire it into `stop_notification`**

In `crates/hook/src/main.rs`, add this function above `stop_notification`:

```rust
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
```

Then update `stop_notification` to set the field:

```rust
fn stop_notification(v: &Value) -> Request {
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    Request {
        kind: RequestKind::Notification,
        project: basename(&cwd),
        project_dir: cwd,
        tool: String::new(),
        summary: "Claude is waiting for you".to_string(),
        detail: String::new(),
        last_message: read_last_message(v),
    }
}
```

Also update `parse_hook_input`'s returned `Request` (line ~45) to add `last_message: String::new(),` so it compiles.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p hook`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/hook/src/main.rs
git commit -m "feat(hook): capture Claude's last message on Stop (field + transcript fallback)"
```

---

### Task 4: Cache the last message in the daemon

**Files:**
- Modify: `crates/server/src/lib.rs` (`Presenter` trait + `handle_request` + tests)
- Modify: `app/src-tauri/src/settings_window.rs` (`AppState` — add `last_message`)
- Modify: `app/src-tauri/src/presenter.rs` (`TauriPresenter` — implement `observe`)
- Modify: `app/src-tauri/src/lib.rs` (init the new `AppState` field)

**Interfaces:**
- Produces:
  - `server::Presenter` gains `fn observe(&self, _req: &Request) {}` (default no-op), called at the top of `handle_request` BEFORE the suppress check.
  - `AppState.last_message: std::sync::Mutex<String>`.
- Consumes: `protocol::Request.last_message` (Task 1).

- [ ] **Step 1: Write the failing test**

Add to `crates/server/src/lib.rs` tests module (extend `FakePresenter` to record observation):

```rust
    #[tokio::test]
    async fn observe_is_called_before_suppression() {
        // Even when suppressed, observe() runs so the last message is cached.
        struct ObservingPresenter { seen: std::sync::Mutex<Option<String>> }
        impl Presenter for ObservingPresenter {
            fn observe(&self, req: &Request) { *self.seen.lock().unwrap() = Some(req.last_message.clone()); }
            fn present(&self, _req: Request, _c: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>> {
                Box::pin(async { Decision::Ask })
            }
        }
        let p = ObservingPresenter { seen: Default::default() };
        let mut r = req("npm test");
        r.last_message = "hello".into();
        let fg = Some(ForegroundInfo { process_name: "Code.exe".into(), title: "x — Mouse Alerts — Visual Studio Code".into() });
        let mut cfg = Config::default();
        cfg.suppress_in_vscode = true; // would suppress present(), but observe still runs
        let _ = handle_request(r, &cfg, fg, &p).await;
        assert_eq!(*p.seen.lock().unwrap(), Some("hello".to_string()));
    }
```

Also update the existing `req(...)` helper in that tests module to add `last_message: String::new(),` to its `Request { ... }` literal.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p server`
Expected: FAIL — `Presenter` has no `observe`; `req` literal missing field also fails to compile.

- [ ] **Step 3: Add `observe` to the trait and call it**

In `crates/server/src/lib.rs`, update the trait and `handle_request`:

```rust
pub trait Presenter: Send + Sync + 'static {
    /// Called for every request before any suppression decision, so side-effects like caching
    /// the last message happen even when the box is suppressed. Default: no-op.
    fn observe(&self, _req: &Request) {}
    fn present(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>>;
}

pub async fn handle_request(
    req: Request,
    cfg: &Config,
    fg: Option<ForegroundInfo>,
    presenter: &dyn Presenter,
) -> Decision {
    presenter.observe(&req);
    if cfg.suppress_in_vscode && !decide_show(fg.as_ref(), &req.project) {
        return Decision::Ask; // suppressed: defer to Claude's normal prompt
    }
    let class = classify(&req.tool, &req.detail, &req.project_dir, cfg);
    presenter.present(req, class).await
}
```

- [ ] **Step 4: Add the `AppState` field and implement `observe`**

In `app/src-tauri/src/settings_window.rs`, add to `AppState` (after `engage_hwnd`):

```rust
    /// Claude's most recently seen last-assistant message (cached from the Stop hook),
    /// used to pick which quick replies to show.
    pub last_message: Mutex<String>,
```

In `app/src-tauri/src/presenter.rs`, add an `observe` impl to `impl Presenter for TauriPresenter` (above `present`):

```rust
    fn observe(&self, req: &Request) {
        if !req.last_message.is_empty() {
            let st = self.app.state::<crate::settings_window::AppState>();
            *st.last_message.lock().unwrap() = req.last_message.clone();
        }
    }
```

In `app/src-tauri/src/lib.rs`, in the `app.manage(settings_window::AppState { ... })` initializer (~line 234), add:

```rust
                last_message: std::sync::Mutex::new(String::new()),
```

- [ ] **Step 5: Run tests + build to verify**

Run: `cargo test -p server`
Expected: PASS.
Run: `cargo build -p app_lib` (compile check only; do NOT run this binary — see Global Constraints)
Expected: compiles.

- [ ] **Step 6: Commit**

```bash
git add crates/server/src/lib.rs app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs
git commit -m "feat(server): observe hook requests and cache Claude's last message in the daemon"
```

---

### Task 5: Foreground — Unicode typing, trigger-button parsing, VS Code foreground check

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add `is_vscode_foreground`, `trigger_button_code`, `type_text`)
- Test: `crates/foreground/src/lib.rs` (tests module — pure parts only)

**Interfaces:**
- Produces:
  - `foreground::is_vscode_foreground(fg: Option<&ForegroundInfo>) -> bool` — true when foreground process is `Code.exe` (any project).
  - `foreground::trigger_button_code(name: &str) -> u16` — `"mb4"`/`"xbutton1"` → 1; anything else → 2 (MB5).
  - `foreground::type_text(hwnd: isize, text: &str, press_enter: bool)` — `#[cfg(windows)]`; foregrounds `hwnd`, types `text` as Unicode, optionally presses Enter.
- Consumes: existing `is_vscode`, `tap_key`.

- [ ] **Step 1: Write the failing tests (pure helpers only)**

Add to `crates/foreground/src/lib.rs` tests module:

```rust
    #[test]
    fn vscode_foreground_ignores_project() {
        assert!(is_vscode_foreground(Some(&fg("Code.exe", "anything"))));
        assert!(is_vscode_foreground(Some(&fg("code.exe", "Other Repo — Visual Studio Code"))));
        assert!(!is_vscode_foreground(Some(&fg("chrome.exe", "YouTube"))));
        assert!(!is_vscode_foreground(None));
    }

    #[test]
    fn trigger_button_code_maps_names() {
        assert_eq!(trigger_button_code("mb5"), 2);
        assert_eq!(trigger_button_code("MB5"), 2);
        assert_eq!(trigger_button_code("mb4"), 1);
        assert_eq!(trigger_button_code("xbutton1"), 1);
        assert_eq!(trigger_button_code("garbage"), 2); // default → MB5
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p foreground`
Expected: FAIL — `is_vscode_foreground` / `trigger_button_code` undefined.

- [ ] **Step 3: Implement the pure helpers + the Win32 typer**

In `crates/foreground/src/lib.rs`, add near `is_vscode` (pure, always compiled):

```rust
/// True when the foreground window belongs to VS Code (`Code.exe`), regardless of project.
/// The quick-reply palette is not project-specific, so any VS Code window qualifies.
pub fn is_vscode_foreground(fg: Option<&ForegroundInfo>) -> bool {
    matches!(fg, Some(info) if is_vscode(&info.process_name))
}

/// Map a configured trigger-button name to its Win32 XBUTTON code: 1 = MB4 (XBUTTON1),
/// 2 = MB5 (XBUTTON2). Unknown values default to MB5. Pure → unit-tested everywhere.
pub fn trigger_button_code(name: &str) -> u16 {
    match name.to_lowercase().as_str() {
        "mb4" | "xbutton1" => 1,
        _ => 2,
    }
}
```

Add the Win32 typer near `exit_fullscreen` (`#[cfg(windows)]`):

```rust
/// Restore focus to `hwnd`, type `text` as Unicode keystrokes, then optionally press Enter.
/// Used by the quick-reply palette after the user clicks a response. Does NOT touch the
/// clipboard. `SetForegroundWindow` is allowed because this fires right after our palette
/// click (our process holds the last-input privilege). Best-effort: errors are swallowed.
#[cfg(windows)]
pub fn type_text(hwnd: isize, text: &str, press_enter: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        for unit in text.encode_utf16() {
            let inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE,
                        ..Default::default()
                    } },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0), wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, ..Default::default()
                    } },
                },
            ];
            SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
        }
        if press_enter {
            tap_key(VK_RETURN);
        }
    }
}
```

- [ ] **Step 4: Run tests + build to verify**

Run: `cargo test -p foreground`
Expected: PASS.
Run: `cargo build -p foreground`
Expected: compiles (Win32 typer builds on Windows).

- [ ] **Step 5: Commit**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): Unicode type_text, trigger-button parsing, vscode-foreground check"
```

---

### Task 6: Settings backend — quick-reply state, commands, registration

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (`AppState` field `reply_hwnd`; `get_quick_replies` + `set_quick_replies` commands)
- Modify: `app/src-tauri/src/lib.rs` (init `reply_hwnd`; register the two commands)
- Test: `app/src-tauri/src/settings_window.rs` (tests module)

**Interfaces:**
- Produces:
  - `AppState.reply_hwnd: Mutex<Option<isize>>` — window handle captured for the pending palette.
  - `#[tauri::command] get_quick_replies(state) -> Value` → `{ enabled, button, default: [..], rules: [{when_contains, responses}] }`.
  - `#[tauri::command] set_quick_replies(app, state, enabled: bool, button: String, default: Vec<String>, rules: Vec<classify::QuickReplyRule>)` — persists and live-updates the mouse hook.
- Consumes: `classify::QuickReplyRule` (Task 2); `foreground::trigger_button_code` (Task 5); `crate::mouse_hook::update` (defined in Task 9 — see note).

**Note on `mouse_hook::update`:** Task 9 creates `crate::mouse_hook`. To keep this task compiling before Task 9 exists, this task adds a temporary inline shim `fn update_hook(_enabled: bool, _button: u16) {}` inside `settings_window.rs` and calls it; Task 9 replaces that call with `crate::mouse_hook::update(...)` and deletes the shim.

- [ ] **Step 1: Write the failing test**

Add to `app/src-tauri/src/settings_window.rs` tests module:

```rust
    #[test]
    fn get_quick_replies_shape() {
        // The JSON exposes enabled/button/default/rules with snake_case rule fields.
        let cfg = classify::Config::default();
        let v = quick_replies_json(&cfg);
        assert_eq!(v["enabled"], true);
        assert_eq!(v["button"], "mb5");
        assert_eq!(v["default"][0], "sounds good");
        assert!(v["rules"].is_array());
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p app_lib quick_replies_shape`
Expected: FAIL — `quick_replies_json` undefined.

- [ ] **Step 3: Implement state, the JSON helper, and the commands**

In `app/src-tauri/src/settings_window.rs`, add to `AppState` (after `last_message`):

```rust
    /// Window handle captured when the quick-reply palette was triggered; the target for
    /// `type_text` when the user clicks a response. `None` when no palette is pending.
    pub reply_hwnd: Mutex<Option<isize>>,
```

Add the pure-ish JSON builder + commands (near `get_settings`):

```rust
/// Build the quick-reply settings JSON (kept separate so it can be unit-tested without a State).
pub fn quick_replies_json(cfg: &classify::Config) -> Value {
    let qr = &cfg.quick_reply;
    json!({
        "enabled": qr.enabled,
        "button": qr.button,
        "default": qr.default,
        "rules": qr.rule,
    })
}

#[tauri::command]
pub fn get_quick_replies(state: tauri::State<AppState>) -> Value {
    let cfg = state.config.lock().unwrap();
    quick_replies_json(&cfg)
}

#[tauri::command]
pub fn set_quick_replies(
    state: tauri::State<AppState>,
    enabled: bool,
    button: String,
    default: Vec<String>,
    rules: Vec<classify::QuickReplyRule>,
) {
    let (enabled, button_code) = {
        let mut cfg = state.config.lock().unwrap();
        cfg.quick_reply.enabled = enabled;
        cfg.quick_reply.button = button.clone();
        cfg.quick_reply.default = default;
        cfg.quick_reply.rule = rules;
        persist(&cfg);
        (cfg.quick_reply.enabled, foreground::trigger_button_code(&cfg.quick_reply.button))
    };
    update_hook(enabled, button_code);
}

/// Temporary shim — replaced by `crate::mouse_hook::update` in the mouse-hook task.
fn update_hook(_enabled: bool, _button: u16) {}
```

In `app/src-tauri/src/lib.rs`: init the field in the `AppState { ... }` initializer:

```rust
                reply_hwnd: std::sync::Mutex::new(None),
```

And register the commands in `tauri::generate_handler![ ... ]` (add to the list):

```rust
            settings_window::get_quick_replies,
            settings_window::set_quick_replies,
```

- [ ] **Step 4: Run test + build to verify**

Run: `cargo test -p app_lib quick_replies_shape`
Expected: PASS.
Run: `cargo build -p app_lib`
Expected: compiles.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs
git commit -m "feat(settings): quick-reply state, get/set_quick_replies commands"
```

---

### Task 7: Palette window scaffold + pure builder

**Files:**
- Create: `app/palette.html`
- Create: `app/src/palette.css`
- Create: `app/src/palette-ui.ts`
- Create: `app/src/palette-ui.test.ts`
- Modify: `app/vite.config.ts` (add `palette` rollup input)
- Modify: `app/src-tauri/tauri.conf.json` (add the `palette` window)
- Modify: `app/src-tauri/src/lib.rs` (warm up the palette window at startup)

**Interfaces:**
- Produces:
  - `buildPalette(responses: string[]): HTMLElement` — a `.qr-palette` div containing one `.qr-item` button per response, with HTML-escaped text.
  - A hidden `palette` Tauri window loading `palette.html`.

- [ ] **Step 1: Write the failing test**

Create `app/src/palette-ui.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { buildPalette } from "./palette-ui";

describe("buildPalette", () => {
  it("renders one button per response with its text", () => {
    const el = buildPalette(["sounds good", "approved"]);
    const items = el.querySelectorAll<HTMLButtonElement>(".qr-item");
    expect(items.length).toBe(2);
    expect(items[0].textContent).toBe("sounds good");
    expect(items[1].textContent).toBe("approved");
  });

  it("escapes HTML in responses (no injection)", () => {
    const el = buildPalette(["<img src=x onerror=alert(1)>"]);
    const item = el.querySelector<HTMLButtonElement>(".qr-item")!;
    expect(item.querySelector("img")).toBeNull();
    expect(item.textContent).toBe("<img src=x onerror=alert(1)>");
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npx vitest run palette-ui`
Expected: FAIL — cannot resolve `./palette-ui`.

- [ ] **Step 3: Implement the builder**

Create `app/src/palette-ui.ts`:

```ts
// Pure builder for the quick-reply palette. Each response becomes a .qr-item button whose
// visible text is the response. Text is escaped (responses are user-authored). No behavior here.
function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

export function buildPalette(responses: string[]): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-palette";
  root.innerHTML = responses
    .map((r) => `<button class="qr-item" type="button">${escapeHtml(r)}</button>`)
    .join("");
  return root;
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cd app && npx vitest run palette-ui`
Expected: PASS.

- [ ] **Step 5: Add the HTML, CSS, vite input, and window**

Create `app/palette.html`:

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Quick Replies</title>
  </head>
  <body>
    <div id="palette-root"></div>
    <script type="module" src="/src/palette.ts"></script>
  </body>
</html>
```

Create `app/src/palette.css`:

```css
html, body { margin: 0; background: transparent; overflow: hidden; }
.qr-palette {
  display: inline-flex; flex-direction: column; gap: 6px; padding: 8px;
  font-family: system-ui, sans-serif;
}
.qr-item {
  appearance: none; border: 1px solid rgba(255,255,255,0.18);
  background: #23262e; color: #f0f0f2; border-radius: 8px;
  padding: 8px 14px; font-size: 14px; text-align: left; white-space: nowrap;
  cursor: pointer; box-shadow: 0 2px 8px rgba(0,0,0,0.35);
}
.qr-item:hover { background: #2f333d; border-color: rgba(255,255,255,0.32); }
```

In `app/vite.config.ts`, add to `rollupOptions.input`:

```ts
        palette: "palette.html",
```

In `app/src-tauri/tauri.conf.json`, add to `app.windows` (after the `settings` window object):

```json
      {
        "label": "palette",
        "url": "palette.html",
        "width": 240,
        "height": 160,
        "decorations": false,
        "transparent": true,
        "shadow": false,
        "alwaysOnTop": true,
        "skipTaskbar": true,
        "resizable": false,
        "visible": false,
        "focus": false
      }
```

In `app/src-tauri/src/lib.rs`, warm up the palette window in `setup` (next to the box warm-up, ~line 208):

```rust
            // Warm up the palette window's WebView2 (same reason as the box: a never-shown
            // window won't run its page JS / event listeners). palette.ts calls palette_warm_done
            // once ready, which hides it again.
            if let Some(win) = app.get_webview_window("palette") {
                let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
                let _ = win.show();
            }
```

- [ ] **Step 6: Typecheck + tests**

Run: `cd app && npx tsc --noEmit`
Expected: passes (note: `palette.ts` does not exist yet — `palette.html` references it; tsc only checks `.ts` files, so this is fine until Task 8. If the build step is run it will fail until Task 8 — do NOT run `npm run build` yet).
Run: `cd app && npx vitest run`
Expected: PASS (all frontend tests including palette-ui).

- [ ] **Step 7: Commit**

```bash
git add app/palette.html app/src/palette.css app/src/palette-ui.ts app/src/palette-ui.test.ts app/vite.config.ts app/src-tauri/tauri.conf.json app/src-tauri/src/lib.rs
git commit -m "feat(palette): window scaffold, pure builder, warm-up"
```

---

### Task 8: Palette backend wiring + frontend events

**Files:**
- Create: `app/src-tauri/src/palette.rs`
- Create: `app/src/palette.ts`
- Modify: `app/src-tauri/src/lib.rs` (`mod palette;`, register commands, add a "Test palette" tray item, blur-hide handler)
- Modify: `app/src-tauri/src/settings_window.rs` (no change unless noted)

**Interfaces:**
- Consumes: `classify::resolve_quick_replies` (Task 2); `foreground::type_text`, `foreground::foreground_window_handle` (existing/Task 5); `AppState.last_message`, `AppState.reply_hwnd` (Tasks 4, 6).
- Produces:
  - `palette::request_show(app: &AppHandle, hwnd: isize)` — compute responses, stash `hwnd`, emit `ma://palette` to the palette window. No-op when there are no responses.
  - Commands: `palette_ready(app, width, height)`, `pick_reply(app, text)`, `palette_dismiss(app)`, `palette_warm_done(app)`, `trigger_palette(app)` (debug).

- [ ] **Step 1: Create the palette backend module**

Create `app/src-tauri/src/palette.rs`:

```rust
use crate::settings_window::AppState;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Whether the palette is currently shown. Drives the MB5 toggle (press again to dismiss)
/// without needing a cross-thread window query in the hook path.
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);

/// Hide the palette, mark it not-visible, and clear the captured target. Safe from any thread.
pub fn dismiss(app: &AppHandle) {
    PALETTE_VISIBLE.store(false, Ordering::Relaxed);
    *app.state::<AppState>().reply_hwnd.lock().unwrap() = None;
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.hide();
        }
    });
}

/// Trigger handler. **Toggle:** if the palette is already visible, dismiss it (MB5 press-again-to-
/// close). Otherwise compute the responses for the cached last message and, if any, show it at the
/// cursor targeting `hwnd` (the window focused when the trigger fired). No-op when empty.
///
/// The palette window is non-focusing (`"focus": false`), so VS Code stays the foreground window
/// while it's up — which is exactly why a second MB5 press still satisfies the hook's
/// VS-Code-foreground gate and reaches this toggle.
pub fn request_show(app: &AppHandle, hwnd: isize) {
    if PALETTE_VISIBLE.load(Ordering::Relaxed) {
        dismiss(app);
        return;
    }
    let (responses, theme, text_scale) = {
        let st = app.state::<AppState>();
        let last = st.last_message.lock().unwrap().clone();
        let cfg = st.config.lock().unwrap();
        (
            classify::resolve_quick_replies(&last, &cfg.quick_reply),
            cfg.theme.clone(),
            cfg.text_scale,
        )
    };
    if responses.is_empty() {
        return;
    }
    *app.state::<AppState>().reply_hwnd.lock().unwrap() = Some(hwnd);
    PALETTE_VISIBLE.store(true, Ordering::Relaxed);
    let payload = json!({ "responses": responses, "theme": theme, "textScale": text_scale });
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.emit("ma://palette", payload);
        }
    });
    spawn_dismiss_watcher(app.clone());
}

/// Auto-dismiss the palette if the cursor stays away from it, so an ignored palette never lingers.
/// Mirrors the alert box's mouse-away timer. Exits as soon as the palette is dismissed by any path.
fn spawn_dismiss_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        const POLL: Duration = Duration::from_millis(150);
        const AWAY_AFTER: Duration = Duration::from_secs(4);
        const BUFFER_PX: i32 = 40;
        let mut away_since: Option<Instant> = None;
        loop {
            tokio::time::sleep(POLL).await;
            if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
                return; // dismissed via pick / MB5 toggle / Esc
            }
            let Some(win) = app.get_webview_window("palette") else { return };
            if !win.is_visible().unwrap_or(false) {
                continue;
            }
            let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { continue };
            let rect = foreground::Rect {
                left: pos.x, top: pos.y,
                right: pos.x + size.width as i32, bottom: pos.y + size.height as i32,
            };
            let outside = foreground::cursor_position()
                .map(|(cx, cy)| foreground::cursor_outside(cx, cy, rect, BUFFER_PX))
                .unwrap_or(false);
            if outside {
                if away_since.get_or_insert_with(Instant::now).elapsed() >= AWAY_AFTER {
                    dismiss(&app);
                    return;
                }
            } else {
                away_since = None;
            }
        }
    });
}

/// Frontend has rendered + measured; size the window to content, place it at the cursor, show it.
#[tauri::command]
pub fn palette_ready(app: AppHandle, width: f64, height: f64) {
    if let Some(win) = app.get_webview_window("palette") {
        let _ = win.set_size(tauri::LogicalSize::new(width.max(80.0), height.max(40.0)));
        crate::position_box_at_cursor(&app, &win, None); // None → +12,+12 from cursor
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        // Non-focusing: do NOT steal foreground (VS Code stays active so MB5-again toggles us).
    }
}

/// User clicked a response: read the captured target, dismiss the palette, then restore focus to
/// the captured window and type it + Enter.
#[tauri::command]
pub fn pick_reply(app: AppHandle, text: String) {
    let hwnd = *app.state::<AppState>().reply_hwnd.lock().unwrap();
    dismiss(&app); // hides, marks not-visible, clears reply_hwnd
    if let Some(h) = hwnd {
        #[cfg(windows)]
        foreground::type_text(h, &text, true);
        #[cfg(not(windows))]
        let _ = (h, &text);
    }
}

/// Dismiss without choosing (Esc, best-effort on a non-focusing window).
#[tauri::command]
pub fn palette_dismiss(app: AppHandle) {
    dismiss(&app);
}

/// Frontend finished its warm-up load; hide the off-screen warm window.
#[tauri::command]
pub fn palette_warm_done(app: AppHandle) {
    if let Some(win) = app.get_webview_window("palette") {
        let _ = win.hide();
    }
}

/// Debug helper (tray "Test palette"): show the palette using the current foreground window as
/// the target. Lets us verify rendering/positioning without a real MB5 press.
#[tauri::command]
pub fn trigger_palette(app: AppHandle) {
    #[cfg(windows)]
    let hwnd = foreground::foreground_window_handle().unwrap_or(0);
    #[cfg(not(windows))]
    let hwnd = 0isize;
    request_show(&app, hwnd);
}
```

- [ ] **Step 2: Create the palette frontend entry**

Create `app/src/palette.ts`:

```ts
import "./theme.css";
import "./palette.css";
import { buildPalette } from "./palette-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("palette-root")!;

listen<{ responses: string[]; theme?: string; textScale?: number }>("ma://palette", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  root.replaceChildren(buildPalette(e.payload.responses));
  // Measure on the next frame, then ask the backend to size + place + show the window.
  requestAnimationFrame(() => {
    const r = root.getBoundingClientRect();
    invoke("palette_ready", { width: Math.ceil(r.width), height: Math.ceil(r.height) });
  });
});

root.addEventListener("click", (ev) => {
  const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>(".qr-item");
  if (btn) invoke("pick_reply", { text: btn.textContent || "" });
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") invoke("palette_dismiss");
});

// Warm-up done: hide the off-screen window the backend showed at startup.
invoke("palette_warm_done").catch(() => {});
```

- [ ] **Step 3: Wire the module, commands, tray item, and blur-hide**

In `app/src-tauri/src/lib.rs`:

Add the module near the other `mod` lines (~line 6):

```rust
mod palette;
```

Register the commands in `tauri::generate_handler![ ... ]`:

```rust
            palette::palette_ready,
            palette::pick_reply,
            palette::palette_dismiss,
            palette::palette_warm_done,
            palette::trigger_palette,
```

Add a "Test palette" tray menu item. Replace the menu construction (~lines 180-182):

```rust
            let test_item = MenuItem::with_id(app, "test", "Test box", true, None::<&str>)?;
            let palette_item = MenuItem::with_id(app, "test_palette", "Test palette", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&test_item, &palette_item, &quit_item])?;
```

And add its handler in `.on_menu_event(...)` (~line 194):

```rust
                    "test_palette" => palette::trigger_palette(app.clone()),
```

No blur-hide handler is needed: the palette is non-focusing (`"focus": false`), so it never holds
focus to lose. Dismissal is handled by `pick_reply`, the MB5 toggle (Task 9), the mouse-away
watcher, and the best-effort Esc listener.

- [ ] **Step 4: Build the daemon (Tauri CLI) and verify the palette renders**

Stop the running daemon, then build with the Tauri CLI (embeds prod assets):

Run:
```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
```
Expected: builds `target/release/app.exe` with no errors.

Run: `Start-Process "target\release\app.exe"`
Then: left-click the tray icon is the panel; RIGHT-click the tray → **Test palette**.
Expected: a small palette with two buttons ("sounds good", "approved") appears near the cursor. Clicking one types into whatever was focused (here, likely the tray/desktop — full typing into VS Code is verified in Task 11). Moving the cursor away (4s) dismisses it; pressing **Test palette** again toggles it closed (the MB5 toggle is verified in Task 11).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/palette.rs app/src/palette.ts app/src-tauri/src/lib.rs
git commit -m "feat(palette): backend wiring (show/ready/pick/dismiss) + frontend events + Test palette"
```

---

### Task 9: Global low-level mouse hook

**Files:**
- Create: `app/src-tauri/src/mouse_hook.rs`
- Modify: `app/src-tauri/Cargo.toml` (add `windows` dep for the hook)
- Modify: `app/src-tauri/src/lib.rs` (`mod mouse_hook;`, install at startup)
- Modify: `app/src-tauri/src/settings_window.rs` (replace `update_hook` shim with `crate::mouse_hook::update`)

**Interfaces:**
- Consumes: `foreground::is_vscode_foreground`, `foreground::foreground_window_handle`, `foreground::current_foreground`, `foreground::trigger_button_code` (Task 5); `palette::request_show` (Task 8).
- Produces:
  - `mouse_hook::install(app: AppHandle, enabled: bool, button_code: u16)` — installs `WH_MOUSE_LL` on a dedicated thread + a receiver that shows the palette.
  - `mouse_hook::update(enabled: bool, button_code: u16)` — live-updates the gate atomics.

- [ ] **Step 1: Add the `windows` dependency**

In `app/src-tauri/Cargo.toml`, add after the `open = "5"` line:

```toml

[target.'cfg(windows)'.dependencies.windows]
version = "0.58"
features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_System_LibraryLoader",
]
```

- [ ] **Step 2: Create the hook module**

Create `app/src-tauri/src/mouse_hook.rs`:

```rust
//! Global low-level mouse hook (WH_MOUSE_LL). While enabled AND VS Code is the foreground
//! window, the configured side button (MB4=XBUTTON1=1 / MB5=XBUTTON2=2) is SWALLOWED and its
//! press shows the quick-reply palette at the cursor. Everywhere else the button passes through.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::OnceLock;
use tauri::AppHandle;

static ENABLED: AtomicBool = AtomicBool::new(false);
static BUTTON: AtomicU16 = AtomicU16::new(2); // default MB5 (XBUTTON2)
static TRIGGER_TX: OnceLock<std::sync::mpsc::Sender<isize>> = OnceLock::new();

/// Live-update the gate (called when the user changes the quick-reply settings).
pub fn update(enabled: bool, button_code: u16) {
    ENABLED.store(enabled, Ordering::Relaxed);
    BUTTON.store(button_code, Ordering::Relaxed);
}

/// Pure decision: should this xbutton event be swallowed (and, on down, trigger the palette)?
/// Extracted so the gating logic is unit-testable without Win32.
pub fn should_act(enabled: bool, configured: u16, pressed: u16, vscode_foreground: bool) -> bool {
    enabled && vscode_foreground && pressed == configured
}

#[cfg(windows)]
pub fn install(app: AppHandle, enabled: bool, button_code: u16) {
    update(enabled, button_code);
    let (tx, rx) = std::sync::mpsc::channel::<isize>();
    let _ = TRIGGER_TX.set(tx);

    // Receiver: turn each trigger into a palette show on the Tauri side.
    std::thread::spawn(move || {
        for hwnd in rx {
            crate::palette::request_show(&app, hwnd);
        }
    });

    // Hook thread: install WH_MOUSE_LL and pump messages (LL hooks require a message loop).
    std::thread::spawn(run_hook_thread);
}

#[cfg(not(windows))]
pub fn install(_app: AppHandle, enabled: bool, button_code: u16) {
    update(enabled, button_code);
}

#[cfg(windows)]
fn run_hook_thread() {
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, SetWindowsHookExW, MSG, WH_MOUSE_LL,
    };
    unsafe {
        let hmod = GetModuleHandleW(None).unwrap_or_default();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), HINSTANCE(hmod.0), 0);
        if hook.is_err() {
            eprintln!("mouse-alerts: failed to install WH_MOUSE_LL hook");
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // LL hook callbacks are delivered while this thread pumps messages.
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn hook_proc(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_XBUTTONDOWN || msg == WM_XBUTTONUP {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let pressed = ((info.mouseData >> 16) & 0xFFFF) as u16; // XBUTTON1=1 / XBUTTON2=2
            let enabled = ENABLED.load(Ordering::Relaxed);
            let configured = BUTTON.load(Ordering::Relaxed);
            let vscode = foreground::is_vscode_foreground(foreground::current_foreground().as_ref());
            if should_act(enabled, configured, pressed, vscode) {
                // Trigger on the DOWN edge only; swallow both edges so VS Code never sees them.
                if msg == WM_XBUTTONDOWN {
                    if let Some(h) = foreground::foreground_window_handle() {
                        if let Some(tx) = TRIGGER_TX.get() {
                            let _ = tx.send(h);
                        }
                    }
                }
                return LRESULT(1); // swallow
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acts_only_when_enabled_in_vscode_for_the_configured_button() {
        assert!(should_act(true, 2, 2, true));    // enabled, MB5, in VS Code → act
        assert!(!should_act(false, 2, 2, true));  // disabled
        assert!(!should_act(true, 2, 1, true));   // wrong button (MB4 pressed)
        assert!(!should_act(true, 2, 2, false));  // not in VS Code
        assert!(should_act(true, 1, 1, true));    // configured MB4, MB4 pressed
    }
}
```

- [ ] **Step 3: Install at startup and replace the shim**

In `app/src-tauri/src/lib.rs`, add the module (~line 6):

```rust
mod mouse_hook;
```

Install the hook in `setup`, after `app.manage(settings_window::AppState { ... })` (so state exists) — read the persisted quick-reply settings from `cfg`:

```rust
            mouse_hook::install(
                app.handle().clone(),
                cfg.quick_reply.enabled,
                foreground::trigger_button_code(&cfg.quick_reply.button),
            );
```

In `app/src-tauri/src/settings_window.rs`, delete the `update_hook` shim and change the call in `set_quick_replies` from `update_hook(enabled, button_code);` to:

```rust
    crate::mouse_hook::update(enabled, button_code);
```

- [ ] **Step 4: Test (pure gate) + build**

Run: `cargo test -p app_lib should_act` — or `cargo test -p app_lib acts_only_when_enabled`
Expected: PASS.
Run:
```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
```
Expected: builds with no errors.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/mouse_hook.rs app/src-tauri/Cargo.toml app/src-tauri/src/lib.rs app/src-tauri/src/settings_window.rs
git commit -m "feat(mouse-hook): global WH_MOUSE_LL trigger for the quick-reply palette"
```

---

### Task 10: Quick Replies drawer UI

**Files:**
- Create: `app/src/qr-editor.ts`
- Create: `app/src/qr-editor.test.ts`
- Modify: `app/src/settings-ui.ts` (add the "Quick Replies" drawer with a mount point + enable/button controls + tip)
- Modify: `app/src/settings.ts` (load via `get_quick_replies`, render the editor, handle add/remove/edit, save via `set_quick_replies`)
- Modify: `app/src/settings-ui.test.ts` (assert the new drawer + controls exist)

**Interfaces:**
- Consumes: `get_quick_replies` / `set_quick_replies` (Task 6).
- Produces:
  - `qr-editor.ts`: `type QuickReplyData = { enabled: boolean; button: string; default: string[]; rules: { when_contains: string; responses: string[] }[] }`.
  - `buildQuickReplyEditor(data: QuickReplyData): HTMLElement` — renders the Default card + one card per rule (matching the approved mockup).
  - `readQuickReplyEditor(root: HTMLElement): QuickReplyData` — reads the current DOM back into data (for saving).

- [ ] **Step 1: Write the failing tests**

Create `app/src/qr-editor.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";

const data: QuickReplyData = {
  enabled: true,
  button: "mb5",
  default: ["sounds good", "approved"],
  rules: [{ when_contains: "Subagent-Driven", responses: ["1. Subagent"] }],
};

describe("buildQuickReplyEditor", () => {
  it("renders a Default card and one card per rule", () => {
    const el = buildQuickReplyEditor(data);
    expect(el.querySelector('.qr-card[data-default]')).toBeTruthy();
    expect(el.querySelectorAll('.qr-card[data-rule]').length).toBe(1);
    // Default responses appear as editable inputs.
    const defResp = el.querySelectorAll<HTMLInputElement>('.qr-card[data-default] .qr-response');
    expect([...defResp].map((i) => i.value)).toEqual(["sounds good", "approved"]);
    // Rule trigger + response render.
    expect(el.querySelector<HTMLInputElement>('.qr-card[data-rule] .qr-trigger')!.value).toBe("Subagent-Driven");
  });

  it("round-trips through read", () => {
    const el = buildQuickReplyEditor(data);
    expect(readQuickReplyEditor(el)).toEqual(data);
  });
});
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd app && npx vitest run qr-editor`
Expected: FAIL — cannot resolve `./qr-editor`.

- [ ] **Step 3: Implement the editor builder + reader**

Create `app/src/qr-editor.ts`:

```ts
// Pure builder/reader for the Quick Replies editor (cards). buildQuickReplyEditor renders the
// data into DOM; readQuickReplyEditor reads the DOM back. settings.ts wires events + save.
export type QuickReplyRule = { when_contains: string; responses: string[] };
export type QuickReplyData = {
  enabled: boolean;
  button: string;
  default: string[];
  rules: QuickReplyRule[];
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

function responseRow(value: string): string {
  return `<div class="qr-response-row">` +
    `<input class="qr-response" type="text" value="${esc(value)}" placeholder="response text" />` +
    `<button class="qr-del-response" type="button" title="Remove">×</button></div>`;
}

function defaultCard(responses: string[]): string {
  return `<div class="qr-card" data-default>` +
    `<div class="qr-card-head">Default <span class="qr-card-sub">(shown when nothing matches)</span></div>` +
    `<div class="qr-responses">${responses.map(responseRow).join("")}</div>` +
    `<button class="qr-add-response" type="button">+ add response</button>` +
    `</div>`;
}

function ruleCard(rule: QuickReplyRule): string {
  return `<div class="qr-card" data-rule>` +
    `<label class="qr-card-head">when message contains:` +
    `<input class="qr-trigger" type="text" value="${esc(rule.when_contains)}" placeholder="trigger phrase" /></label>` +
    `<div class="qr-responses">${rule.responses.map(responseRow).join("")}</div>` +
    `<div class="qr-card-foot">` +
    `<button class="qr-add-response" type="button">+ add response</button>` +
    `<button class="qr-del-rule" type="button">delete rule</button></div>` +
    `</div>`;
}

export function buildQuickReplyEditor(data: QuickReplyData): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-editor";
  root.innerHTML =
    defaultCard(data.default) +
    data.rules.map(ruleCard).join("") +
    `<button class="qr-add-rule" type="button">+ Add rule</button>`;
  return root;
}

export function readQuickReplyEditor(root: HTMLElement): QuickReplyData {
  const readResponses = (card: Element): string[] =>
    [...card.querySelectorAll<HTMLInputElement>(".qr-response")]
      .map((i) => i.value)
      .filter((v) => v.length > 0);

  const def = root.querySelector<HTMLElement>('.qr-card[data-default]');
  const rules: QuickReplyRule[] = [...root.querySelectorAll<HTMLElement>('.qr-card[data-rule]')].map((card) => ({
    when_contains: card.querySelector<HTMLInputElement>(".qr-trigger")!.value,
    responses: readResponses(card),
  }));

  // enabled/button live outside the editor (in the drawer header controls); settings.ts merges
  // them in. Here we report the editor-local fields and leave enabled/button at sensible reads
  // from data-* set by settings.ts.
  return {
    enabled: root.dataset.enabled !== "false",
    button: root.dataset.button || "mb5",
    default: def ? readResponses(def) : [],
    rules,
  };
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npx vitest run qr-editor`
Expected: PASS.

- [ ] **Step 5: Add the drawer shell + CSS hooks in settings-ui.ts**

In `app/src/settings-ui.ts`, add a tip to the `TIPS` object:

```ts
  quickReplies: "Press your side mouse button in VS Code to pop canned replies near the cursor; click one to type it and send. Set which replies appear based on Claude's last message.",
```

Add a new drawer to the `DRAWERS` array (after the "Media" drawer):

```ts
  { name: "Quick Replies", body:
      row("Enable quick replies", toggle("qr_enabled"), TIPS.quickReplies) +
      `<div class="sp-row"><span class="sp-row-label">Trigger button</span>` +
      `<select class="sp-select" data-setting="qr_button" data-type="select">` +
      `<option value="mb5">MB5 (front side)</option><option value="mb4">MB4 (back side)</option>` +
      `</select></div>` +
      `<div data-qr-mount></div>`,
  },
```

Note: the `qr_enabled` toggle and `qr_button` select are handled specially in `settings.ts` (they are not generic `set_setting` keys), so the existing generic toggle handler must skip them — handled in Step 6.

- [ ] **Step 6: Wire load/save/add/remove in settings.ts**

In `app/src/settings.ts`, add imports at the top:

```ts
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";
```

After the initial `invoke<Settings>("get_settings").then(reflect)...` block, add the quick-reply load + wiring:

```ts
const qrMount = panel.querySelector<HTMLElement>("[data-qr-mount]")!;
let qrData: QuickReplyData = { enabled: true, button: "mb5", default: [], rules: [] };

function renderQr() {
  const editor = buildQuickReplyEditor(qrData);
  editor.dataset.enabled = String(qrData.enabled);
  editor.dataset.button = qrData.button;
  qrMount.replaceChildren(editor);
}

async function saveQr() {
  const editor = qrMount.querySelector<HTMLElement>(".qr-editor");
  if (editor) {
    const read = readQuickReplyEditor(editor);
    qrData = { ...read, enabled: qrData.enabled, button: qrData.button };
  }
  await invoke("set_quick_replies", {
    enabled: qrData.enabled,
    button: qrData.button,
    default: qrData.default,
    rules: qrData.rules,
  });
}

invoke<QuickReplyData>("get_quick_replies").then((d) => {
  qrData = d;
  renderQr();
  // reflect enable toggle + button select
  const t = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="qr_enabled"]');
  if (t) t.setAttribute("aria-checked", String(d.enabled));
  const sel = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="qr_button"]');
  if (sel) sel.value = d.button;
}).catch(() => {});
```

In the delegated `click` handler, BEFORE the generic `.sp-toggle` block, special-case the quick-reply enable toggle and the editor buttons. Add this near the top of the handler (after the `head` drawer block):

```ts
  // Quick-reply enable toggle (not a generic set_setting key).
  const qrToggle = el.closest<HTMLButtonElement>('.sp-toggle[data-setting="qr_enabled"]');
  if (qrToggle) {
    const on = qrToggle.getAttribute("aria-checked") !== "true";
    qrToggle.setAttribute("aria-checked", String(on));
    qrData.enabled = on;
    await saveQr();
    return;
  }

  // Quick-reply editor buttons (add/remove rule + response). Mutate qrData, re-render, save.
  if (el.closest(".qr-editor")) {
    const editor = qrMount.querySelector<HTMLElement>(".qr-editor")!;
    // Sync current input values into qrData before structural edits.
    const read = readQuickReplyEditor(editor);
    qrData = { ...read, enabled: qrData.enabled, button: qrData.button };

    if (el.closest(".qr-add-rule")) {
      qrData.rules.push({ when_contains: "", responses: [""] });
    } else if (el.closest(".qr-del-rule")) {
      const card = el.closest<HTMLElement>('.qr-card[data-rule]')!;
      const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
      if (idx >= 0) qrData.rules.splice(idx, 1);
    } else if (el.closest(".qr-add-response")) {
      const card = el.closest<HTMLElement>(".qr-card")!;
      if (card.hasAttribute("data-default")) qrData.default.push("");
      else {
        const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
        if (idx >= 0) qrData.rules[idx].responses.push("");
      }
    } else if (el.closest(".qr-del-response")) {
      const row = el.closest<HTMLElement>(".qr-response-row")!;
      const card = el.closest<HTMLElement>(".qr-card")!;
      const rIdx = [...card.querySelectorAll(".qr-response-row")].indexOf(row);
      if (card.hasAttribute("data-default")) qrData.default.splice(rIdx, 1);
      else {
        const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
        if (idx >= 0) qrData.rules[idx].responses.splice(rIdx, 1);
      }
    } else {
      return; // click inside the editor but not on a button — let inputs behave normally
    }
    renderQr();
    await saveQr();
    return;
  }
```

Add a `change` handler for the trigger-button select and a `blur`/`change` save for text inputs (after the existing `input` listener):

```ts
panel.addEventListener("change", async (e) => {
  const sel = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select[data-setting="qr_button"]');
  if (sel) { qrData.button = sel.value; await saveQr(); return; }
  // Editing a trigger/response text field: persist on change (fires on blur/Enter).
  if ((e.target as HTMLElement).closest(".qr-editor")) { await saveQr(); }
});
```

- [ ] **Step 7: Update settings-ui.test.ts**

Add to `app/src/settings-ui.test.ts` (inside the `buildPanel` describe):

```ts
  it("has a Quick Replies drawer with enable toggle, button select, and a mount point", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-toggle[data-setting="qr_enabled"]')).toBeTruthy();
    expect(el.querySelector('.sp-select[data-setting="qr_button"]')).toBeTruthy();
    expect(el.querySelector('[data-qr-mount]')).toBeTruthy();
  });
```

- [ ] **Step 8: Add minimal CSS for the editor**

Append to `app/src/settings.css` (use existing variables/colors where possible; these are plain, theme-neutral):

```css
.qr-editor { display: flex; flex-direction: column; gap: 10px; margin-top: 8px; }
.qr-card { border: 1px solid rgba(128,128,128,0.3); border-radius: 8px; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
.qr-card-head { font-weight: 600; font-size: 12px; display: flex; flex-direction: column; gap: 4px; }
.qr-card-sub { font-weight: 400; opacity: 0.7; }
.qr-responses { display: flex; flex-direction: column; gap: 4px; }
.qr-response-row { display: flex; gap: 4px; }
.qr-response, .qr-trigger { flex: 1; min-width: 0; padding: 4px 6px; border-radius: 6px; border: 1px solid rgba(128,128,128,0.4); background: rgba(0,0,0,0.15); color: inherit; }
.qr-del-response, .qr-del-rule { cursor: pointer; background: transparent; border: none; color: inherit; opacity: 0.7; }
.qr-add-response, .qr-add-rule { cursor: pointer; align-self: flex-start; background: transparent; border: 1px dashed rgba(128,128,128,0.5); border-radius: 6px; padding: 4px 8px; color: inherit; }
.qr-card-foot { display: flex; justify-content: space-between; align-items: center; }
.sp-select { padding: 4px 6px; border-radius: 6px; }
```

- [ ] **Step 9: Typecheck + tests + build**

Run: `cd app && npx tsc --noEmit`
Expected: passes.
Run: `cd app && npx vitest run`
Expected: PASS (all, including qr-editor + settings-ui).
Run:
```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
```
Expected: builds.

Then `Start-Process "target\release\app.exe"`, open the panel, open **Quick Replies**: toggle enable, switch the trigger button, add/remove a rule and responses, edit text. Reopen the panel to confirm the values persisted.

- [ ] **Step 10: Commit**

```bash
git add app/src/qr-editor.ts app/src/qr-editor.test.ts app/src/settings-ui.ts app/src/settings.ts app/src/settings-ui.test.ts app/src/settings.css
git commit -m "feat(settings): Quick Replies drawer (card editor) with persistence"
```

---

### Task 11: End-to-end manual verification + docs

**Files:**
- Modify: `CLAUDE.md` (document the feature)
- (No code; this task verifies the integrated behavior that can't be unit-tested.)

**Interfaces:** none.

- [ ] **Step 1: Update CLAUDE.md**

Add a section to `CLAUDE.md` after the "Alert kinds & the pause / exit-fullscreen feature" section:

```markdown
## Quick Replies (mouse-driven canned responses)

Press a side mouse button (default **MB5**; configurable to MB4) while **VS Code is the
foreground window** to pop a small palette of canned replies at the cursor; clicking one
restores focus to VS Code and types the reply + Enter (no keyboard). For replying to Claude
Code without leaving the mouse.

- A global `WH_MOUSE_LL` hook (`app/src-tauri/src/mouse_hook.rs`) swallows the configured
  XBUTTON only when enabled AND foreground is `Code.exe`; elsewhere the button passes through.
  It captures the foreground HWND on the press and signals the palette.
- The palette (`app/src-tauri/src/palette.rs` + `app/src/palette.ts`) is its own focusable
  window; click-away (blur) or Esc dismisses it. On pick, `foreground::type_text` does
  `SetForegroundWindow(captured)` + Unicode `SendInput` + Enter (no clipboard).
- Which replies show is decided by `classify::resolve_quick_replies`: case-insensitive
  substring rules matched against **Claude's last message**, falling back to a Default set.
  The last message is cached from the **Stop** hook (`last_assistant_message`, else parsed
  from `transcript_path`) via `Presenter::observe` → `AppState.last_message`.
- Edit replies/rules in the tray panel's **Quick Replies** drawer. Config lives in
  `classify::Config.quick_reply` (`[quick_reply]` + `[[quick_reply.rule]]` in `config.toml`).
- Tray **Test palette** shows the palette on demand (targets the current foreground window).
```

- [ ] **Step 2: Run the full test + build gate**

Run: `cargo test`
Expected: PASS (all crates).
Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS + clean typecheck.
Run:
```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
```
Expected: builds `target/release/app.exe`.

- [ ] **Step 3: Rebuild the hook and verify it still works**

Run: `cargo build --release -p hook`
Expected: builds `target/release/mouse-alerts-hook.exe`.

- [ ] **Step 4: Manual end-to-end verification**

Relaunch: `Start-Process "target\release\app.exe"`.

1. In the panel → Quick Replies: ensure enabled, button = MB5. Add a rule `when contains: Subagent-Driven` → response `1. Subagent`.
2. In a VS Code terminal running Claude Code, let Claude finish a turn (fires the Stop hook → caches the last message). Confirm the hook log shows the event: check `%TEMP%\mouse-alerts-hook.log`.
3. With the VS Code terminal focused, press **MB5**. Expect the palette at the cursor showing the Default replies (or the rule's reply if Claude's last message contained "Subagent-Driven").
4. Click a reply → it should type into the terminal and press Enter.
5. Press MB5 again (palette up, VS Code still foreground) → palette toggles closed without typing. Also: move the cursor away for 4s → it auto-dismisses.
6. Press MB5 outside VS Code (e.g. on the desktop) → nothing happens, and MB5 still works normally there.

Record any deviations. Known risk to confirm here (per the spec): that re-activating VS Code returns focus to the terminal input (not just the window) so the text lands in the right place.

- [ ] **Step 5: Commit**

```bash
git add CLAUDE.md
git commit -m "docs(CLAUDE): document the Quick Replies feature"
```

---

## Self-Review

**Spec coverage:**
- Trigger (MB5, swallow, VS Code-gated, user-assignable) → Tasks 5 (parse), 9 (hook), 6/10 (config + UI). ✓
- Palette at cursor, click → type + Enter, focus restore → Tasks 7, 8 (window/show/pick), 5 (`type_text`). ✓
- Dismiss (MB5-again / mouse-away / Esc): MB5 press-again-to-close via the `PALETTE_VISIBLE` toggle in `request_show` (Task 8), enabled by the non-focusing palette window (VS Code stays foreground so the second press passes the hook gate); plus a mouse-away watcher and best-effort Esc (Task 8). ✓
- Rule model (Default + trigger rules, case-insensitive substring, union/dedup, default fallback) → Task 2. ✓
- Last-message source (Stop hook `last_assistant_message`, transcript fallback, cached) → Tasks 1, 3, 4. ✓
- Management UI (card-per-rule drawer) → Task 10. ✓
- Config schema (`[quick_reply]` snake_case) → Task 2; casing honored. ✓
- Protocol change (one optional field) → Task 1. ✓
- Testing (pure logic unit-tested; native verified by running) → each task's tests + Task 11. ✓
- Multiple-windows limitation (most-recent global) → inherent in `AppState.last_message` single slot; documented in spec, acceptable. ✓

**Placeholder scan:** No TBD/TODO; every code step shows full code. The only intentional temporary is the `update_hook` shim in Task 6, explicitly replaced in Task 9. ✓

**Type consistency:** `last_message` (protocol/hook/server/state) consistent; `QuickReplyRule { when_contains, responses }` identical across classify, the `set_quick_replies` signature, and the frontend payload (snake_case nested). `trigger_button_code` returns `u16` used by `BUTTON: AtomicU16` and `should_act`. `resolve_quick_replies(&str, &QuickReplyConfig) -> Vec<String>` consumed by `palette::request_show`. `buildQuickReplyEditor`/`readQuickReplyEditor`/`QuickReplyData` consistent between `qr-editor.ts`, its test, and `settings.ts`. ✓
