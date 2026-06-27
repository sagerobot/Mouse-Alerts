# Pause & Exit-Fullscreen on Alert Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When the user clicks **OK** on a "waiting" or "question" alert, optionally pause playing media and drop the watched window out of fullscreen, with a game-mode master switch that suppresses both.

**Architecture:** Three new `bool` config fields drive the behavior. The foreground window is captured at alert-appearance time; on the user's affirmative OK click the frontend invokes a new `engage_alert` backend command that (unless game-mode is on) sends the media play/pause key and, if enabled and the captured window is still fullscreen, focuses it and sends Esc. The actions are tied to the click — not the alert appearing — so ignoring stays silent and the click grants the `SetForegroundWindow` privilege Esc needs.

**Tech Stack:** Rust (Tauri 2, `windows` crate 0.58, `serde`/`toml`), TypeScript frontend (Vitest), Win32 input synthesis.

## Global Constraints

- **Qualifying alert kinds:** `RequestKind::Notification` and `RequestKind::Question` only. Never `Approval`.
- **Config defaults (verbatim):** `pause_on_alert = true`, `exit_fullscreen_on_alert = false`, `game_mode = false`.
- **Config key casing:** snake_case in `config.toml`/`set_setting` (`pause_on_alert`, `exit_fullscreen_on_alert`, `game_mode`); camelCase in `get_settings` JSON/frontend (`pauseOnAlert`, `exitFullscreenOnAlert`, `gameMode`).
- **Esc only when fullscreen:** never send Esc unless `is_fullscreen(hwnd)` is true at engage time. Never send F11. Never minimize.
- **Win32 functions are `#[cfg(windows)]`**, mirroring the existing `current_foreground`/`cursor_position` in `crates/foreground/src/lib.rs`. Pure predicates are always compiled and unit-tested.
- **Rust tests:** run from repo root, e.g. `cargo test -p classify`. **Frontend tests:** run from `app/`, e.g. `npx vitest run src/render.test.ts`.
- **Branch:** all work lands on `feat/pause-exit-fullscreen-on-alert` (already checked out).

---

## File Structure

- `crates/classify/src/lib.rs` — three new `Config` bool fields + defaults (Task 1).
- `crates/foreground/src/lib.rs` — pure `rect_is_fullscreen` predicate (Task 2) and Win32 helpers `foreground_window_handle`, `is_fullscreen`, `send_media_play_pause`, `exit_fullscreen` (Task 3).
- `crates/foreground/Cargo.toml` — two extra `windows` features (Task 3).
- `app/src-tauri/src/settings_window.rs` — `apply_setting`/`get_settings` wiring + `AppState.engage_hwnd` field (Task 4).
- `app/src-tauri/src/presenter.rs` — capture the foreground handle in `present()`, new `engage_alert` command (Task 5).
- `app/src-tauri/src/lib.rs` — register `engage_alert`, init `engage_hwnd` (Task 5).
- `app/src/render.ts` + `app/src/render.test.ts` — `onEngage` callback on the OK button (Task 6).
- `app/src/main.ts` — pass `() => invoke("engage_alert")` as `onEngage` (Task 6).
- `app/src/settings-ui.ts` + `app/src/settings-ui.test.ts` — three toggle rows + `setGameModeLock` helper (Task 7).
- `app/src/settings.ts` + `app/src/settings.css` — bind the new toggles, apply the game-mode lock (Task 7).

---

### Task 1: Config fields

**Files:**
- Modify: `crates/classify/src/lib.rs`
- Test: `crates/classify/src/lib.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Produces: `Config { pause_on_alert: bool, exit_fullscreen_on_alert: bool, game_mode: bool, .. }` with defaults `true`/`false`/`false`.

- [ ] **Step 1: Write the failing test**

Add to the `tests` module in `crates/classify/src/lib.rs`:

```rust
#[test]
fn media_action_fields_default_and_round_trip() {
    let c = Config::default();
    assert_eq!(c.pause_on_alert, true);
    assert_eq!(c.exit_fullscreen_on_alert, false);
    assert_eq!(c.game_mode, false);
    // Absent keys fall back to defaults.
    let from_empty = Config::from_toml("").unwrap();
    assert_eq!(from_empty.pause_on_alert, true);
    assert_eq!(from_empty.exit_fullscreen_on_alert, false);
    assert_eq!(from_empty.game_mode, false);
    // Changed values survive a to_toml/from_toml round trip.
    let mut c2 = Config::default();
    c2.pause_on_alert = false;
    c2.exit_fullscreen_on_alert = true;
    c2.game_mode = true;
    let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
    assert_eq!(back.pause_on_alert, false);
    assert_eq!(back.exit_fullscreen_on_alert, true);
    assert_eq!(back.game_mode, true);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p classify media_action_fields_default_and_round_trip`
Expected: FAIL to compile — `no field pause_on_alert on type Config`.

- [ ] **Step 3: Add the fields, defaults, and Default wiring**

In the `Config` struct in `crates/classify/src/lib.rs`, after the `launch_at_login` field, add:

```rust
    #[serde(default = "default_pause_on_alert")]
    pub pause_on_alert: bool,
    #[serde(default = "default_exit_fullscreen_on_alert")]
    pub exit_fullscreen_on_alert: bool,
    #[serde(default = "default_game_mode")]
    pub game_mode: bool,
```

After `fn default_launch_at_login() -> bool { true }`, add:

```rust
fn default_pause_on_alert() -> bool { true }
fn default_exit_fullscreen_on_alert() -> bool { false }
fn default_game_mode() -> bool { false }
```

In the `impl Default for Config`, after `launch_at_login: default_launch_at_login(),`, add:

```rust
            pause_on_alert: default_pause_on_alert(),
            exit_fullscreen_on_alert: default_exit_fullscreen_on_alert(),
            game_mode: default_game_mode(),
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p classify`
Expected: PASS (all classify tests).

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(config): pause_on_alert, exit_fullscreen_on_alert, game_mode fields"
```

---

### Task 2: Fullscreen predicate (pure)

**Files:**
- Modify: `crates/foreground/src/lib.rs`
- Test: `crates/foreground/src/lib.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: the existing `pub struct Rect { left, top, right, bottom: i32 }`.
- Produces: `pub fn rect_is_fullscreen(window: Rect, monitor: Rect) -> bool`.

- [ ] **Step 1: Write the failing test**

Add to the `tests` module in `crates/foreground/src/lib.rs`:

```rust
#[test]
fn fullscreen_means_window_covers_the_whole_monitor() {
    let monitor = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
    // Exact monitor coverage → fullscreen.
    assert!(rect_is_fullscreen(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, monitor));
    // Slight overshoot (some fullscreen windows extend past edges) → still fullscreen.
    assert!(rect_is_fullscreen(Rect { left: -1, top: -1, right: 1921, bottom: 1081 }, monitor));
    // Maximized: taskbar (48px) still visible, so bottom stops short → NOT fullscreen.
    assert!(!rect_is_fullscreen(Rect { left: 0, top: 0, right: 1920, bottom: 1032 }, monitor));
    // A small windowed video → NOT fullscreen.
    assert!(!rect_is_fullscreen(Rect { left: 100, top: 100, right: 900, bottom: 600 }, monitor));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p foreground fullscreen_means_window_covers_the_whole_monitor`
Expected: FAIL to compile — `cannot find function rect_is_fullscreen`.

- [ ] **Step 3: Implement the predicate**

In `crates/foreground/src/lib.rs`, after the `cursor_outside` function (before the `#[cfg(windows)] cursor_position`), add:

```rust
/// True when `window` covers `monitor`'s full bounds (real fullscreen). A merely *maximized*
/// window stops at the work area (taskbar still visible), so its bottom/right fall short and it
/// returns false. `<=`/`>=` (not `==`) so windows that overshoot the monitor edge still count.
pub fn rect_is_fullscreen(window: Rect, monitor: Rect) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p foreground`
Expected: PASS (all foreground tests).

- [ ] **Step 5: Commit**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): rect_is_fullscreen predicate"
```

---

### Task 3: Win32 foreground/input helpers

**Files:**
- Modify: `crates/foreground/Cargo.toml`
- Modify: `crates/foreground/src/lib.rs`

**Interfaces:**
- Consumes: `rect_is_fullscreen` (Task 2).
- Produces (all `#[cfg(windows)]`):
  - `pub fn foreground_window_handle() -> Option<isize>`
  - `pub fn is_fullscreen(hwnd: isize) -> bool`
  - `pub fn send_media_play_pause()`
  - `pub fn exit_fullscreen(hwnd: isize)`

> No unit tests: these are thin Win32 wrappers with no pure logic (the testable part is `rect_is_fullscreen`, covered in Task 2). Verification is "it compiles" here and the manual checklist in Task 8.

- [ ] **Step 1: Add the required `windows` features**

In `crates/foreground/Cargo.toml`, extend the `features` list to include two more entries:

```toml
[target.'cfg(windows)'.dependencies.windows]
version = "0.58"
features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_System_Threading",
    "Win32_System_ProcessStatus",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_Graphics_Gdi",
]
```

- [ ] **Step 2: Implement the helpers**

In `crates/foreground/src/lib.rs`, after the existing `#[cfg(windows)] current_foreground` function (before `#[cfg(test)]`), add:

```rust
/// Raw HWND of the current foreground window as an `isize` (so it can be stashed across
/// threads and handed back to `is_fullscreen`/`exit_fullscreen`). `None` if there is none.
#[cfg(windows)]
pub fn foreground_window_handle() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() { None } else { Some(hwnd.0 as isize) }
    }
}

/// True if the window for `hwnd` covers its monitor's full bounds (see `rect_is_fullscreen`).
#[cfg(windows)]
pub fn is_fullscreen(hwnd: isize) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: core::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let window = Rect { left: wr.left, top: wr.top, right: wr.right, bottom: wr.bottom };
        let m = mi.rcMonitor;
        let monitor = Rect { left: m.left, top: m.top, right: m.right, bottom: m.bottom };
        rect_is_fullscreen(window, monitor)
    }
}

/// Send a single key tap (down+up) to whatever has focus, via the system input queue.
#[cfg(windows)]
unsafe fn tap_key(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, ..Default::default() } },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, dwFlags: KEYEVENTF_KEYUP, ..Default::default() },
            },
        },
    ];
    SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
}

/// Tap the system media play/pause key. Routed system-wide to the active media session, so it
/// pauses (or resumes) whatever is playing without needing a target window.
#[cfg(windows)]
pub fn send_media_play_pause() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_MEDIA_PLAY_PAUSE;
    unsafe { tap_key(VK_MEDIA_PLAY_PAUSE) }
}

/// Bring `hwnd` to the foreground and send it Esc, to drop a fullscreen video back to windowed.
/// `SetForegroundWindow` is allowed here because the caller fires this right after the user
/// clicked our box, so our process holds the last-input privilege Windows requires.
#[cfg(windows)]
pub fn exit_fullscreen(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        tap_key(VK_ESCAPE);
    }
}
```

- [ ] **Step 3: Verify it compiles**

Run: `cargo build -p foreground`
Expected: builds with no errors.

- [ ] **Step 4: Run the crate tests (unchanged, still green)**

Run: `cargo test -p foreground`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/foreground/Cargo.toml crates/foreground/src/lib.rs
git commit -m "feat(foreground): window-handle, is_fullscreen, media-pause, exit-fullscreen helpers"
```

---

### Task 4: Settings panel backend wiring

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs`
- Test: `app/src-tauri/src/settings_window.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: `Config` fields from Task 1.
- Produces:
  - `apply_setting` accepts keys `pause_on_alert`, `exit_fullscreen_on_alert`, `game_mode`.
  - `get_settings` JSON gains `pauseOnAlert`, `exitFullscreenOnAlert`, `gameMode`.
  - `AppState` gains `pub engage_hwnd: Mutex<Option<isize>>` (consumed by Task 5).

- [ ] **Step 1: Write the failing test**

Add to the `tests` module in `app/src-tauri/src/settings_window.rs`:

```rust
#[test]
fn apply_setting_updates_media_action_keys() {
    let mut c = classify::Config::default();
    assert!(apply_setting(&mut c, "pause_on_alert", &serde_json::json!(false)));
    assert_eq!(c.pause_on_alert, false);
    assert!(apply_setting(&mut c, "exit_fullscreen_on_alert", &serde_json::json!(true)));
    assert_eq!(c.exit_fullscreen_on_alert, true);
    assert!(apply_setting(&mut c, "game_mode", &serde_json::json!(true)));
    assert_eq!(c.game_mode, true);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p app apply_setting_updates_media_action_keys`
Expected: FAIL — assertions fail (keys return false / values unchanged) because the keys are not handled yet.

- [ ] **Step 3: Add the apply_setting cases**

In `apply_setting` in `app/src-tauri/src/settings_window.rs`, after the `"sound_only_when_away"` arm, add:

```rust
        "pause_on_alert"          => { if let Some(b) = value.as_bool() { cfg.pause_on_alert = b; } }
        "exit_fullscreen_on_alert"=> { if let Some(b) = value.as_bool() { cfg.exit_fullscreen_on_alert = b; } }
        "game_mode"               => { if let Some(b) = value.as_bool() { cfg.game_mode = b; } }
```

- [ ] **Step 4: Expose the keys in get_settings**

In `get_settings` in the same file, add to the `json!` object (after `"launchAtLogin": cfg.launch_at_login,`):

```rust
        "pauseOnAlert": cfg.pause_on_alert,
        "exitFullscreenOnAlert": cfg.exit_fullscreen_on_alert,
        "gameMode": cfg.game_mode,
```

- [ ] **Step 5: Add the engage_hwnd slot to AppState**

In the `AppState` struct in the same file, after the `sessions` field, add:

```rust
    /// Raw HWND (as isize) of the foreground window captured when the current qualifying alert
    /// was shown; the target for `exit_fullscreen` when the user clicks OK. `None` otherwise.
    pub engage_hwnd: Mutex<Option<isize>>,
}
```

(Replace the struct's closing `}` with the field + `}` above.)

- [ ] **Step 6: Do NOT build/commit yet**

Adding `engage_hwnd` to `AppState` here makes the `app` crate fail to compile until Task 5 updates the `AppState` construction in `lib.rs`. That is expected — these two tasks share one compile unit. Leave the changes uncommitted and proceed to Task 5, which completes the construction, runs `cargo test -p app`, and commits Task 4 + Task 5 source together (Task 5 Step 4).

---

### Task 5: Capture handle + engage_alert command

**Files:**
- Modify: `app/src-tauri/src/presenter.rs`
- Modify: `app/src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `foreground::foreground_window_handle`, `foreground::is_fullscreen`, `foreground::send_media_play_pause`, `foreground::exit_fullscreen` (Task 3); `AppState.engage_hwnd`, `Config.pause_on_alert/exit_fullscreen_on_alert/game_mode` (Tasks 1, 4).
- Produces: `#[tauri::command] pub fn engage_alert(app: AppHandle)`, registered in `lib.rs`.

- [ ] **Step 1: Capture the foreground handle in present()**

In `app/src-tauri/src/presenter.rs`, inside `present()`, immediately after the permit is acquired (the line `let _permit = sem.acquire_owned().await.expect("semaphore closed");`), add:

```rust
            // Capture the window the user is on (e.g. a fullscreen video) *before* our box can
            // steal focus, for a later Esc on engage. Only for qualifying kinds (the ones with an
            // OK button that can engage); clear it otherwise so a stale handle isn't reused.
            {
                let st = app.state::<crate::settings_window::AppState>();
                let qualifying = matches!(req.kind, RequestKind::Notification | RequestKind::Question);
                *st.engage_hwnd.lock().unwrap() =
                    if qualifying { foreground::foreground_window_handle() } else { None };
            }
```

- [ ] **Step 2: Add the engage_alert command and init engage_hwnd**

At the end of `app/src-tauri/src/presenter.rs`, add:

```rust
/// Called by the frontend when the user clicks OK on a qualifying (waiting/question) alert —
/// the affirmative "I'm dealing with it now" action. Pauses media and/or exits fullscreen per
/// the live settings. A no-op when `game_mode` is on. Ignoring the box (× / auto-dismiss) does
/// not call this, so it never fires for ignored alerts.
#[tauri::command]
pub fn engage_alert(app: AppHandle) {
    let (pause, exit_fs, game) = {
        let st = app.state::<crate::settings_window::AppState>();
        let cfg = st.config.lock().unwrap();
        (cfg.pause_on_alert, cfg.exit_fullscreen_on_alert, cfg.game_mode)
    };
    if game {
        return;
    }
    if pause {
        foreground::send_media_play_pause();
    }
    if exit_fs {
        let hwnd = {
            let st = app.state::<crate::settings_window::AppState>();
            *st.engage_hwnd.lock().unwrap()
        };
        if let Some(h) = hwnd {
            if foreground::is_fullscreen(h) {
                foreground::exit_fullscreen(h);
            }
        }
    }
}
```

In `app/src-tauri/src/lib.rs`, in the `AppState` construction (the `app.manage(settings_window::AppState { .. })` block in `setup`), add the new field after `sessions: ...,`:

```rust
                engage_hwnd: std::sync::Mutex::new(None),
```

In `lib.rs`, add `presenter::engage_alert,` to the `tauri::generate_handler![ .. ]` list (next to `presenter::box_ready,`).

- [ ] **Step 3: Build and run the app crate tests**

Run: `cargo test -p app`
Expected: PASS — including `apply_setting_updates_media_action_keys` from Task 4.

- [ ] **Step 4: Commit (covers Task 4 + Task 5 source)**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs
git commit -m "feat(presenter): engage_alert command pauses media and exits fullscreen on OK"
```

---

### Task 6: Frontend engage callback on OK

**Files:**
- Modify: `app/src/render.ts`
- Modify: `app/src/main.ts`
- Test: `app/src/render.test.ts`

**Interfaces:**
- Consumes: the `engage_alert` command (Task 5).
- Produces: `renderBox(p, onDecision, onEngage?)` where `onEngage?: () => void | Promise<void>` runs on the OK click of notification/question boxes, before `onDecision("ask")`.

- [ ] **Step 1: Write the failing test**

Add to the `describe("renderBox", ...)` block in `app/src/render.test.ts`:

```ts
  it("calls onEngage then defers when OK is clicked on a waiting alert", () => {
    const onDecision = vi.fn();
    const onEngage = vi.fn();
    const el = renderBox({ ...base, kind: "notification", summary: "Claude is waiting for you" }, onDecision, onEngage);
    (el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement).click();
    expect(onEngage).toHaveBeenCalledTimes(1);
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("does NOT call onEngage when the alert is ignored via the X close", () => {
    const onDecision = vi.fn();
    const onEngage = vi.fn();
    const el = renderBox({ ...base, kind: "question", summary: "Which DB?", detail: "A\nB" }, onDecision, onEngage);
    (el.querySelector(".ma-close") as HTMLButtonElement).click();
    expect(onEngage).not.toHaveBeenCalled();
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("does NOT call onEngage for an approval's Approve/Deny", () => {
    const onEngage = vi.fn();
    const el = renderBox(base, () => {}, onEngage);
    (el.querySelector('[data-action="allow"]') as HTMLButtonElement).click();
    (el.querySelector('[data-action="deny"]') as HTMLButtonElement).click();
    expect(onEngage).not.toHaveBeenCalled();
  });
```

- [ ] **Step 2: Run test to verify it fails**

Run (from `app/`): `npx vitest run src/render.test.ts`
Expected: FAIL — `onEngage` is not a parameter, so it's never called.

- [ ] **Step 3: Add the onEngage parameter and wire the OK click**

In `app/src/render.ts`, change the `renderBox` signature:

```ts
export function renderBox(
  p: Payload,
  onDecision: (d: "allow" | "deny" | "ask") => void,
  onEngage?: () => void | Promise<void>,
): HTMLElement {
```

Replace the notification/question actions block:

```ts
  // Actions. Notification + question get a single OK that engages then defers ("ask").
  if (p.kind === "notification" || p.kind === "question") {
    const ok = button("ask", "OK");
    ok.addEventListener("click", async () => {
      await onEngage?.();
      onDecision("ask");
    });
    box.appendChild(actions([ok]));
    return box;
  }
```

(The `×` close handler and the Approve/Deny handlers are unchanged — they never call `onEngage`.)

- [ ] **Step 4: Pass onEngage from main.ts**

In `app/src/main.ts`, change the `renderBox` call in the `ma://show` listener:

```ts
  const box = renderBox(
    e.payload,
    (d) => invoke("submit_decision", { decision: d }),
    () => invoke("engage_alert"),
  );
```

- [ ] **Step 5: Run tests to verify they pass**

Run (from `app/`): `npx vitest run src/render.test.ts`
Expected: PASS (all renderBox tests, including the three new ones).

- [ ] **Step 6: Commit**

```bash
git add app/src/render.ts app/src/main.ts app/src/render.test.ts
git commit -m "feat(ui): OK click engages (pause/exit-fullscreen) before deferring"
```

---

### Task 7: Settings panel toggles + game-mode lock

**Files:**
- Modify: `app/src/settings-ui.ts`
- Modify: `app/src/settings.ts`
- Modify: `app/src/settings.css`
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `get_settings` keys `pauseOnAlert`, `exitFullscreenOnAlert`, `gameMode` (Task 4); `set_setting` keys `pause_on_alert`, `exit_fullscreen_on_alert`, `game_mode`.
- Produces: three toggle rows in the panel; `export function setGameModeLock(panel: HTMLElement, on: boolean): void` that disables/greys the two media toggles while game mode is on.

- [ ] **Step 1: Write the failing tests**

Add to `app/src/settings-ui.test.ts` (and update the import line to include the new export):

```ts
import { buildPanel, setGameModeLock } from "./settings-ui";
```

```ts
describe("media action settings", () => {
  it("renders the three media-action toggles", () => {
    const el = buildPanel();
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert", "game_mode"]) {
      expect(el.querySelector(`.sp-toggle[data-setting="${key}"]`), key).toBeTruthy();
    }
  });

  it("setGameModeLock disables the two media toggles while game mode is on", () => {
    const el = buildPanel();
    setGameModeLock(el, true);
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`)!.hasAttribute("disabled")).toBe(true);
    }
    setGameModeLock(el, false);
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`)!.hasAttribute("disabled")).toBe(false);
    }
  });
});
```

- [ ] **Step 2: Run tests to verify they fail**

Run (from `app/`): `npx vitest run src/settings-ui.test.ts`
Expected: FAIL — `setGameModeLock` is not exported / toggles not found.

- [ ] **Step 3: Add the tips, the drawer, and the lock helper**

In `app/src/settings-ui.ts`, add to the `TIPS` object:

```ts
  pauseOnAlert: "When you click OK on a waiting or question alert, pause whatever video or music is playing so you can focus on Claude.",
  exitFullscreenOnAlert: "When you click OK on a waiting or question alert, drop the fullscreen video out of fullscreen so it stops covering your screen.",
  gameMode: "Playing a game? Turn this on so alerts never pause or touch your fullscreen window. The two options above are ignored while this is on.",
```

In the `DRAWERS` array, add a new drawer before the `"General"` entry:

```ts
  { name: "Media", body:
      row("Pause media on alert", toggle("pause_on_alert"), TIPS.pauseOnAlert) +
      row("Exit fullscreen on alert", toggle("exit_fullscreen_on_alert"), TIPS.exitFullscreenOnAlert) +
      row("Game mode", toggle("game_mode"), TIPS.gameMode),
  },
```

At the end of `app/src/settings-ui.ts`, add the exported helper:

```ts
// Game mode overrides the two media-action toggles, so grey them out (and block clicks) while
// it is on. Pure DOM mutation over the given panel so it can be unit-tested.
export function setGameModeLock(panel: HTMLElement, on: boolean): void {
  for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
    const t = panel.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`);
    if (t) t.toggleAttribute("disabled", on);
    const rowEl = t?.closest<HTMLElement>(".sp-row");
    if (rowEl) rowEl.classList.toggle("sp-row-disabled", on);
  }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run (from `app/`): `npx vitest run src/settings-ui.test.ts`
Expected: PASS.

- [ ] **Step 5: Bind the toggles and apply the lock in settings.ts**

In `app/src/settings.ts`, update the import:

```ts
import { buildPanel, setGameModeLock } from "./settings-ui";
```

Extend the `Settings` type with three booleans:

```ts
type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean;
};
```

Extend the `CAMEL` map:

```ts
const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode",
};
```

In `reflect(s)`, after the `.sp-toggle` loop sets `aria-checked`, add (so the lock reflects the persisted game-mode state on load):

```ts
  setGameModeLock(panel, !!s.gameMode);
```

In the delegated click handler's `.sp-toggle` branch, guard disabled toggles and re-apply the lock when game mode itself is toggled. Replace the existing `if (toggle) { ... }` block with:

```ts
  const toggle = el.closest<HTMLButtonElement>(".sp-toggle");
  if (toggle) {
    if (toggle.hasAttribute("disabled")) return;
    const on = toggle.getAttribute("aria-checked") !== "true";
    toggle.setAttribute("aria-checked", String(on));
    await setSetting(toggle.dataset.setting!, on);
    if (toggle.dataset.setting === "game_mode") setGameModeLock(panel, on);
    return;
  }
```

- [ ] **Step 6: Add the disabled-row style**

In `app/src/settings.css`, add:

```css
.sp-row-disabled { opacity: 0.45; }
.sp-row-disabled .sp-toggle { pointer-events: none; }
```

- [ ] **Step 7: Run the full frontend test suite**

Run (from `app/`): `npx vitest run`
Expected: PASS (all frontend tests).

- [ ] **Step 8: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts app/src/settings.ts app/src/settings.css
git commit -m "feat(settings): media-action toggles with game-mode override"
```

---

### Task 8: Full build + manual verification

**Files:** none (verification only).

> **Deploy note (from project memory):** the daemon runs from `target/release/app.exe` with autostart and **locks the exe** — stop the running instance (tray → Quit, or kill `app.exe`) before building, or the build fails.

- [ ] **Step 1: Stop the running daemon**

Quit Mouse Alerts from the tray (or end the `app.exe` process) so the release build isn't blocked by the file lock.

- [ ] **Step 2: Full workspace test + build**

Run: `cargo test` (repo root) — Expected: PASS across `classify`, `foreground`, `app`.
Run (from `app/`): `npx vitest run` — Expected: PASS.
Run (from `app/src-tauri`): `cargo build --release` (or the project's usual release command) — Expected: builds `app.exe`.

- [ ] **Step 3: Manual scenarios**

Launch the freshly built app and verify:

1. **Fullscreen YouTube in Firefox**, defaults (`pauseOnAlert` on, `exitFullscreenOnAlert` off, `gameMode` off): trigger a "waiting" alert, click **OK** → video **pauses**, stays fullscreen (exit toggle off). Click ignore (×) on a second alert → video keeps playing.
2. Turn **Exit fullscreen on alert** on → repeat scenario 1's OK → video pauses **and** drops out of fullscreen.
3. **Windowed** video, exit toggle on → OK → pauses, does **not** send Esc (window wasn't fullscreen; nothing odd happens to the window).
4. Turn **Game mode** on → the two media toggles grey out; trigger waiting/question + OK → **no** pause, **no** Esc.
5. **Approval** alert (e.g. tray "Test box" → the `git push` sample) + Approve → no pause/Esc regardless of toggles.
6. Toggle each setting, confirm it persists across an app restart (written to `%APPDATA%\mouse-alerts\config.toml`).

- [ ] **Step 4: Commit any fixes found during manual testing**

```bash
git add -A
git commit -m "fix: address manual-verification findings for pause/exit-fullscreen"
```

(Skip if no fixes were needed.)
