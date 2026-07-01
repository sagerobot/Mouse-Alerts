# Suppress Background-Task Alerts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Suppress the Stop-hook "Waiting for you" alert when Claude Code only ended its turn to wait on a background task, gated behind a default-on settings toggle.

**Architecture:** The hook detects a non-empty `background_tasks` array in the Stop payload and sets a new `Request.has_background_tasks` wire flag; the daemon suppresses the notification via a pure predicate gated by a new `Config.suppress_on_background_tasks` (default true), edited from the tray panel's Attention drawer.

**Tech Stack:** Rust (`protocol`/`hook`/`classify`/`server`/`app` crates), vanilla TypeScript + Vitest (settings panel).

## Global Constraints

- **Windows-only.** PowerShell 5.1 default shell — keep any `.ps1` ASCII-only.
- **`cargo test`/`cargo build`** are for compile-checks + unit tests only; never launch the app binary from cargo. Frontend from `app/`: `npx vitest run`, `npx tsc --noEmit`.
- **Config casing:** snake_case in Rust/`config.toml`/`set_setting`; camelCase in `get_settings` JSON + frontend.
- **Config field pattern:** each `Config` field has `#[serde(default = "default_x")]` + a `fn default_x()` + an entry in `impl Default for Config`.
- **Backward compatibility:** the new wire field uses `#[serde(default)]`; every existing `Request { .. }` literal must add `has_background_tasks: false` (or the computed value) so the workspace compiles.
- **Exact names (verbatim):** wire field `Request.has_background_tasks: bool`; hook helper `has_background_tasks(v: &Value) -> bool`; config key `suppress_on_background_tasks` (bool, default `true`) / frontend `suppressOnBackgroundTasks`; predicate `suppress_notification(kind, has_bg, flag) -> bool`.
- **Detection rule:** a non-empty `background_tasks` array means "background work pending." Only emptiness is checked (item shape undocumented). Absent/null/empty/non-array → false.
- **Scope:** only the Stop-hook **Notification**. Approvals/Questions never carry the field and are never suppressed by this feature.

---

## File Structure

- `crates/protocol/src/lib.rs` — `Request.has_background_tasks` wire field.
- `crates/hook/src/main.rs` — `has_background_tasks` helper + set the field in the Stop notification.
- `crates/classify/src/lib.rs` — `Config.suppress_on_background_tasks` + default.
- `crates/server/src/lib.rs` — `suppress_notification` predicate + gate in `handle_request`.
- `app/src-tauri/src/settings_window.rs` — `apply_setting` / `get_settings` for the key.
- `app/src/settings-ui.ts` / `settings.ts` — Attention-drawer toggle + `Settings` type/`CAMEL`.

---

## Task 1: Detect background tasks and put it on the wire

**Files:**
- Modify: `crates/protocol/src/lib.rs` (`Request.has_background_tasks` + literals)
- Modify: `crates/hook/src/main.rs` (`has_background_tasks` helper; set field; literals)
- Test: inline `#[cfg(test)]` in protocol + hook

**Interfaces:**
- Produces: `Request.has_background_tasks: bool` (`#[serde(default)]`); hook `fn has_background_tasks(v: &serde_json::Value) -> bool`; the Stop notification's `Request` carries the computed flag.

- [ ] **Step 1: Write the failing tests**

In `crates/protocol/src/lib.rs` `#[cfg(test)] mod tests`, add:

```rust
    #[test]
    fn request_defaults_has_background_tasks_when_absent() {
        let json = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert!(!back.has_background_tasks);
    }
```

In `crates/hook/src/main.rs` `#[cfg(test)] mod tests`, add:

```rust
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
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p protocol && cargo test -p hook`
Expected: FAIL to compile (`has_background_tasks` field/fn don't exist).

- [ ] **Step 3: Implement**

In `crates/protocol/src/lib.rs`, add the field to `Request` (after `last_message`):

```rust
    /// True when the Stop payload's `background_tasks` array was non-empty (Claude ended its
    /// turn with background work pending). `#[serde(default)]` so older frames parse as false,
    /// and non-Stop requests (which never set it) stay false.
    #[serde(default)]
    pub has_background_tasks: bool,
```

Add `has_background_tasks: false` to the two `Request { .. }` literals in the protocol tests (the `request_round_trips_through_a_frame` literal and the `request_round_trips_last_message` literal).

In `crates/hook/src/main.rs`, add the helper (near `stop_notification`, before it):

```rust
/// True iff the Stop payload carries a non-empty `background_tasks` array (Claude ended its
/// turn only to wait on background work). Absent / null / empty / non-array → false. Pure.
fn has_background_tasks(v: &Value) -> bool {
    v["background_tasks"].as_array().map_or(false, |a| !a.is_empty())
}
```

In `stop_notification`, set the field (replace the `Request { .. }` literal's trailing field list to include it):

```rust
    Request {
        kind: RequestKind::Notification,
        project: basename(&cwd),
        project_dir: cwd,
        tool: String::new(),
        summary: "Claude is waiting for you".to_string(),
        detail: String::new(),
        last_message: read_last_message(v),
        has_background_tasks: has_background_tasks(v),
    }
```

Add `has_background_tasks: false` to the `parse_hook_input` `Request { .. }` literal (the one ending `..., last_message: String::new() }`).

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p protocol && cargo test -p hook`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/protocol/src/lib.rs crates/hook/src/main.rs
git commit -m "feat(hook): detect background_tasks and flag it on the Request"
```

---

## Task 2: Config flag + daemon suppression gate

**Files:**
- Modify: `crates/classify/src/lib.rs` (`Config.suppress_on_background_tasks` + default)
- Modify: `crates/server/src/lib.rs` (`suppress_notification` predicate + `handle_request` gate; test literals)
- Test: inline `#[cfg(test)]` in classify + server

**Interfaces:**
- Consumes: `Request.has_background_tasks` (Task 1).
- Produces: `Config.suppress_on_background_tasks: bool` (default `true`); `server::suppress_notification(kind: RequestKind, has_bg: bool, flag: bool) -> bool`.

- [ ] **Step 1: Write the failing tests**

In `crates/classify/src/lib.rs` `#[cfg(test)]`, add:

```rust
    #[test]
    fn config_default_suppresses_background_task_alerts() {
        assert!(Config::default().suppress_on_background_tasks);
    }
```

In `crates/server/src/lib.rs` `#[cfg(test)]`, add the predicate truth table and a handle_request suppression test (the module already has `FakePresenter`, `Config`, `handle_request`, and a `Request` literal to model on):

```rust
    #[test]
    fn suppress_notification_only_for_notification_with_flag_and_bg() {
        use protocol::RequestKind::*;
        assert!(suppress_notification(Notification, true, true));
        assert!(!suppress_notification(Notification, true, false)); // flag off
        assert!(!suppress_notification(Notification, false, true)); // no background task
        assert!(!suppress_notification(Approval, true, true));      // not a notification
        assert!(!suppress_notification(Question, true, true));      // not a notification
    }

    #[tokio::test]
    async fn suppresses_notification_when_background_tasks_pending() {
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let req = Request {
            kind: RequestKind::Notification,
            project: "p".into(), project_dir: "d".into(), tool: String::new(),
            summary: "Claude is waiting for you".into(), detail: String::new(),
            last_message: String::new(), has_background_tasks: true,
        };
        let cfg = Config::default(); // suppress_on_background_tasks defaults true
        let d = handle_request(req, &cfg, None, &fp).await;
        assert_eq!(d, Decision::Ask); // suppressed → Ask, presenter never consulted
    }
```

(If the existing server tests use a shared `RequestKind` import, reuse it; otherwise the `use protocol::RequestKind::*;` inside the first test is self-contained.)

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p classify && cargo test -p server`
Expected: FAIL to compile (`suppress_on_background_tasks` / `suppress_notification` don't exist).

- [ ] **Step 3: Implement**

In `crates/classify/src/lib.rs`, add the field to `Config` (e.g. after `keep_spotify_playing`, before `quick_reply`):

```rust
    #[serde(default = "default_suppress_on_background_tasks")]
    pub suppress_on_background_tasks: bool,
```

Add the default fn (near the other `default_*` fns):

```rust
fn default_suppress_on_background_tasks() -> bool { true }
```

Add the field to `impl Default for Config` (the literal), using the default fn:

```rust
            suppress_on_background_tasks: default_suppress_on_background_tasks(),
```

In `crates/server/src/lib.rs`, add `RequestKind` to the protocol import (line 3):

```rust
use protocol::{write_frame, Decision, Request, RequestKind, Response};
```

Add the predicate (top-level, before `handle_request`):

```rust
/// Whether a request should be silently dropped because Claude only stopped to wait on a
/// background task it started. True ONLY for a Notification with the flag on and background
/// tasks pending — never for Approval/Question (those never carry the flag).
pub fn suppress_notification(kind: RequestKind, has_bg: bool, flag: bool) -> bool {
    flag && has_bg && matches!(kind, RequestKind::Notification)
}
```

In `handle_request`, add the gate right after `observe` (before the `suppress_in_vscode` check):

```rust
    presenter.observe(&req);
    if suppress_notification(req.kind, req.has_background_tasks, cfg.suppress_on_background_tasks) {
        return Decision::Ask; // Claude only paused for a background task → stay silent
    }
    if cfg.suppress_in_vscode && !decide_show(fg.as_ref(), &req.project) {
        return Decision::Ask; // suppressed: defer to Claude's normal prompt
    }
```

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p classify && cargo test -p server && cargo build -p app`
Expected: PASS; app compiles.

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs crates/server/src/lib.rs
git commit -m "feat(server): suppress waiting notification when background tasks pending"
```

---

## Task 3: Settings toggle (backend + panel)

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (`apply_setting`, `get_settings`)
- Modify: `app/src/settings-ui.ts` (Attention-drawer toggle + tip)
- Modify: `app/src/settings.ts` (`Settings` type + `CAMEL`)
- Test: inline `#[cfg(test)]` in settings_window; `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `Config.suppress_on_background_tasks` (Task 2).
- Produces: `get_settings` JSON adds `suppressOnBackgroundTasks`; `apply_setting` handles `"suppress_on_background_tasks"`; panel toggle `data-setting="suppress_on_background_tasks"`.

- [ ] **Step 1: Write the failing tests**

In `app/src-tauri/src/settings_window.rs` `#[cfg(test)]`, add:

```rust
    #[test]
    fn apply_setting_handles_suppress_on_background_tasks() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "suppress_on_background_tasks", &serde_json::json!(false)));
        assert!(!c.suppress_on_background_tasks);
    }
```

In `app/src/settings-ui.test.ts`, add (match the existing buildPanel-query style):

```ts
describe("background-task suppression", () => {
  it("has a suppress-during-background-tasks toggle in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-toggle[data-setting="suppress_on_background_tasks"]')).not.toBeNull();
  });
});
```

(Reuse the existing `import { buildPanel } from "./settings-ui";` if present.)

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p app settings_window` and `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL (key not handled / toggle absent).

- [ ] **Step 3: Implement**

In `app/src-tauri/src/settings_window.rs` `apply_setting` (the `match key` block), add an arm:

```rust
        "suppress_on_background_tasks" => { if let Some(b) = value.as_bool() { cfg.suppress_on_background_tasks = b; } }
```

In `get_settings` (the `json!` block), add:

```rust
        "suppressOnBackgroundTasks": cfg.suppress_on_background_tasks,
```

In `app/src/settings-ui.ts`, add a tip to `TIPS`:

```ts
  suppressBg: "Silence the 'waiting for you' alert when Claude only paused to wait on a background task it started. You'll still be alerted when it actually needs you. (Requires a recent Claude Code.)",
```

Add a row to the **Attention** drawer body (after the existing "Only play when away" row):

```ts
      row("Silence during background tasks", toggle("suppress_on_background_tasks"), TIPS.suppressBg),
```

In `app/src/settings.ts`, add to the `Settings` type:

```ts
  suppressOnBackgroundTasks: boolean;
```

Add to the `CAMEL` map (so `reflect` sets the toggle's checked state automatically):

```ts
  suppress_on_background_tasks: "suppressOnBackgroundTasks",
```

(No other `settings.ts` change: the generic `.sp-toggle` click handler already persists any `data-setting` toggle via `set_setting`, and `reflect` reads `CAMEL` to set `aria-checked`.)

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p app && cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS (Rust + all frontend suites); tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src/settings-ui.ts app/src/settings.ts app/src/settings-ui.test.ts
git commit -m "feat(settings): toggle for silencing alerts during background tasks"
```

---

## Task 4: Full verification pass

**Files:** none (verification only).

- [ ] **Step 1: Rust — whole workspace**

Run: `cargo test`
Expected: PASS (protocol/hook/classify/server/app updated + existing tests green).

- [ ] **Step 2: Frontend — typecheck + tests**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: no type errors; all suites PASS.

- [ ] **Step 3: Manual smoke (documented; requires a real Stop event)**

Rebuild the hook (`cargo build --release -p hook`) and the daemon (`cd app && npx tauri build --no-bundle`, stopping the running daemon first), relaunch, then in a Claude Code session dispatch a background agent and end the turn: no "Waiting for you" box should appear. Flip the Attention-drawer toggle off and confirm the box returns. (End-to-end can't be unit-tested; this is the acceptance gate.)

- [ ] **Step 4: Commit any doc tweaks (if needed)**

```bash
git add -A
git commit -m "chore(suppress-bg-alerts): verification pass"
```

---

## Self-Review Notes

- **Spec coverage:** §1 detection (hook helper + wire field) → Task 1; §2 wire type → Task 1; §3 gating (config default + predicate + handle_request gate) → Task 2; §4 settings (apply_setting/get_settings + panel toggle + Settings/CAMEL) → Task 3; testing matrix → per-task + Task 4; non-goals (only Notification; only emptiness checked; no session_crons) respected — `suppress_notification` matches only `Notification`, `has_background_tasks` checks only emptiness.
- **Type consistency:** `Request.has_background_tasks: bool` (Task 1) consumed by Task 2's predicate + gate; `suppress_notification(kind, has_bg, flag)` signature identical in its definition (Task 2) and tests; `Config.suppress_on_background_tasks` (Task 2) consumed by the gate + Task 3's settings; frontend `suppressOnBackgroundTasks` (camelCase) ↔ `suppress_on_background_tasks` (snake_case) consistent with the codebase convention.
- **Placeholder scan:** no TBD/TODO; every code step shows concrete code. Every `Request { .. }` literal site (protocol tests, hook `parse_hook_input`/`stop_notification`, server test) is named for the `has_background_tasks` addition so the workspace compiles.
