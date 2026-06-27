# Pause & Exit-Fullscreen on Alert — Design

**Date:** 2026-06-27
**Status:** Approved, ready for implementation planning

## Motivation

When Claude needs the user back at the terminal while they're watching a video,
the alert box floats on top but the video keeps playing (audio) and, if it's
fullscreen, covers the screen. The user wants the act of *engaging* with the
alert to also pause the video and drop it out of fullscreen — but only when they
choose to engage, and never while gaming.

The driving constraint, in the user's words: *"I want intentionally ignoring the
alerts to be a thing."* So the disruptive actions must fire on an affirmative
user action (clicking **OK**), not when the alert appears. Ignored alerts stay
silent and (in a future feature) flow to a planned ambient "bubble dock."

## Goals

- On an affirmative click, optionally **pause** whatever media is playing.
- On an affirmative click, optionally **exit fullscreen** of the window the user
  was watching.
- A **game-mode** master switch that suppresses both actions, as a manual
  placeholder until the future bubble-dock feature handles gaming properly.
- Three plain on/off toggles in the existing tray settings panel.

## Non-goals (explicitly out of scope)

- The ambient **bubble dock** for pending alerts — its own future project.
- **Automatic** game-vs-video detection (exclusive-D3D / process classification).
  Game mode is a manual toggle for now.
- F11 browser-chrome fullscreen handling, and any `minimize` fallback (rejected
  as too disruptive).
- Auto-resuming the video later — resume stays manual.

## Qualifying alerts

The actions can fire only for alerts that send the user back to the terminal:

- `RequestKind::Notification` — the "Claude is waiting for you" Stop-hook alert.
- `RequestKind::Question` — `AskUserQuestion`.

**Not** `RequestKind::Approval`: approvals are answered in the box itself with one
click (Approve/Deny), so there's nothing to "go back" to. These two kinds are
exactly the ones whose box renders a single **OK** button today
(`render.ts`), which becomes the engage affordance.

## The three settings

New `bool` fields on `classify::Config`, persisted to `config.toml`, surfaced in
the tray panel:

| Config key (snake_case)   | Panel / JSON (camelCase) | Default | Meaning |
|---------------------------|--------------------------|---------|---------|
| `pause_on_alert`          | `pauseOnAlert`           | `true`  | On engage, send the system media play/pause key. Works for **fullscreen and windowed** media — no fullscreen condition. |
| `exit_fullscreen_on_alert`| `exitFullscreenOnAlert`  | `false` | On engage, exit fullscreen of the captured window — **only if it is still actually fullscreen**. Off by default (more intrusive). |
| `game_mode`               | `gameMode`               | `false` | Master "do not disturb my fullscreen app." While on, **suppresses both** actions regardless of their own toggles. |

In the panel, while `game_mode` is on, the other two toggles are visually greyed
out to make the override obvious.

## Trigger model: engage on click, not on appearance

The two qualifying boxes render an **OK** button and a **×** close, which today
both call `onDecision("ask")` (defer to terminal). This design gives them
distinct meanings:

- **OK = "I'm dealing with it now"** → run the enabled actions, then defer as
  today.
- **× = "ignore / dismiss for now"** → defer, run **nothing**. (Feeds the future
  bubble dock.)
- **Auto-dismiss** (mouse-away timeout, focus into the project's VS Code,
  backstop timeout) → run **nothing**. Walking away is not engaging.

The hook decision semantics are unchanged: OK and × both still resolve the
decision to `Ask` (defer). OK merely carries an extra *engage* side-effect.

## Why the click also makes exit-fullscreen *work*

`SetForegroundWindow` is normally blocked by Windows, but it is permitted for the
process that received the last input event. Because the user just clicked **OK**
on our box (our process), we hold that privilege at exactly the moment we need to
focus the video window and send it Esc. Tying the action to the click is both the
right UX and the reliable implementation.

## Behavior details

### Capture at appearance time

When `present()` is about to show a box for a qualifying kind, capture the
current foreground window handle **before** the box steals focus, and stash it
(with the kind) in a shared slot. This is the video/game window the Esc must
later target — by click time the box has focus, so "the foreground window" would
be wrong.

### Pause (`pause_on_alert`)

Synthesize the media key `VK_MEDIA_PLAY_PAUSE` (0xB3) via `SendInput`
(keydown+keyup). It is routed system-wide to whatever holds the media session, so
it needs no window targeting and works for fullscreen and windowed media alike.
(It is a toggle; if media is already paused this would resume it — acceptable
edge case, since a fresh "waiting" alert implies the user was watching.)

### Exit fullscreen (`exit_fullscreen_on_alert`)

1. Read the captured window handle.
2. Compute `is_fullscreen(hwnd)` **live** — skip entirely if it's no longer
   fullscreen (the guard against stray Esc into a windowed app).
3. `SetForegroundWindow(hwnd)` (allowed via the click's input privilege), then
   `SendInput` an **Esc** keydown/keyup to it.

Esc is the standard exit for HTML5/DOM video fullscreen (the common "watching a
video" case) and is a harmless no-op for F11 chrome-fullscreen, so it never makes
things worse. No F11 is ever sent (it would toggle and risk a worse state). No
minimize fallback.

### Game mode (`game_mode`)

Read live at engage time; when `true`, return immediately without running either
action. The normal box still shows and defers exactly as today.

## Architecture & where changes land

### `crates/classify` (`Config`)

- Add `pause_on_alert: bool` (default `true`), `exit_fullscreen_on_alert: bool`
  (default `false`), `game_mode: bool` (default `false`) with `#[serde(default
  = ...)]` helpers, matching the existing field style.
- Defaults flow through `Default`, `from_toml`, `to_toml` like the current
  settings fields.

### `crates/foreground`

- `foreground_window_handle() -> Option<isize>` — the raw `HWND` of the current
  foreground window (as `isize` so it can be stashed across threads).
- `rect_is_fullscreen(window: Rect, monitor: Rect) -> bool` — **pure, unit-
  tested** predicate: the window rect covers the full monitor bounds (taskbar
  included), which distinguishes true fullscreen from a merely maximized window
  (which stops at the work area).
- `is_fullscreen(hwnd: isize) -> bool` — Win32 glue: `GetWindowRect` +
  `MonitorFromWindow`/`GetMonitorInfo`, fed to `rect_is_fullscreen`.
- `send_media_play_pause()` — `SendInput` of `VK_MEDIA_PLAY_PAUSE`.
- `exit_fullscreen(hwnd: isize)` — `SetForegroundWindow` + `SendInput` Esc.

  Win32-only functions are `#[cfg(windows)]`, mirroring the existing
  `current_foreground`/`cursor_position` pattern; the pure predicate is always
  compiled and tested.

### `app/src-tauri/src/presenter.rs`

- In `present()`, for qualifying kinds, capture `foreground_window_handle()` and
  store an engage target (`{ hwnd, kind }`) in a shared slot (a new
  `Mutex<Option<EngageTarget>>`, alongside `Pending` or in `AppState`). Set it
  just before emitting `ma://show`; clear it when the box hides.
- Add `#[tauri::command] fn engage_alert(app)`:
  - Read live `pause_on_alert`, `exit_fullscreen_on_alert`, `game_mode` from
    `AppState`.
  - If `game_mode`, return.
  - If `pause_on_alert`, `foreground::send_media_play_pause()`.
  - If `exit_fullscreen_on_alert`, read the stored handle; if
    `foreground::is_fullscreen(hwnd)`, `foreground::exit_fullscreen(hwnd)`.
- Register `engage_alert` in the `invoke_handler!` list in `lib.rs`.

### `app/src-tauri/src/settings_window.rs`

- `apply_setting`: add `pause_on_alert`, `exit_fullscreen_on_alert`, `game_mode`
  bool cases.
- `get_settings`: expose `pauseOnAlert`, `exitFullscreenOnAlert`, `gameMode`.
- Unit tests extend `apply_setting_updates_known_keys`.

### Frontend (`app/src/render.ts`, `main.ts`, `settings-ui.ts`)

- In `render.ts`, the OK handler for notification/question becomes: `await
  invoke("engage_alert")` **then** `onDecision("ask")`. The `×` close and the
  auto-dismiss paths are unchanged (decision only, no engage). Plumb an
  `onEngage` callback from `main.ts` so `render.ts` stays free of direct
  `invoke` (matching how `onDecision` is injected today).
- `settings-ui.ts`: three new toggle rows with onboarding tooltips matching the
  existing rows; when `gameMode` is on, disable/grey the other two rows.

## Data-flow walkthrough (single-screen laptop, fullscreen YouTube)

1. Claude finishes → Stop hook → `Notification` request over the pipe.
2. `present()` captures the Firefox HWND (fullscreen) into the engage slot, emits
   `ma://show`; the always-on-top box pops over the video. Nothing is disrupted
   yet.
3. User clicks **OK**. Frontend calls `engage_alert`:
   - `pause_on_alert` (on) → media key → YouTube pauses.
   - `exit_fullscreen_on_alert` (if on) → HWND still fullscreen →
     `SetForegroundWindow(Firefox)` + Esc → Firefox leaves fullscreen.
   - Then `submit_decision("ask")` defers to the terminal and hides the box.
4. User sees windowed, paused Firefox and tabs to Claude.

If instead the user **ignores** the box (× or walks away), no media key and no
Esc are sent — the video plays on.

## Edge cases

- **Windowed video + `exit_fullscreen_on_alert` on:** pause fires; Esc is skipped
  because `is_fullscreen(hwnd)` is false. Correct.
- **`game_mode` on:** neither action fires even if the per-action toggles are on.
- **`SetForegroundWindow` refused** (privilege lost for some reason): Esc may land
  on the wrong window; acceptable and rare. No minimize fallback by decision.
- **Media already paused:** media key resumes it — accepted edge case.
- **Captured handle no longer valid** (window closed): `is_fullscreen` returns
  false → Esc skipped.

## Testing

- **Pure / unit:** `rect_is_fullscreen` (fullscreen vs maximized vs windowed) in
  `foreground`; `Config` defaults + TOML round-trip in `classify`;
  `apply_setting` known-key coverage in `settings_window`.
- **Manual integration** (Win32 input synthesis and `SetForegroundWindow` can't
  be unit-tested headlessly): fullscreen YouTube in Firefox, click OK, confirm
  pause + un-fullscreen; repeat windowed; repeat with `game_mode` on; repeat with
  each toggle off.
