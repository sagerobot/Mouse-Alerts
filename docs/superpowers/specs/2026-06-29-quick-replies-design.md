# Quick Replies — Design

**Date:** 2026-06-29
**Status:** Approved (pending implementation plan)

## Summary

A mouse-driven quick-reply palette for replying to **Claude Code** in VS Code's
terminal without touching the keyboard. Pressing a configured side mouse button
(default **MB5**) while VS Code is focused pops a small palette of canned
responses at the cursor. Clicking one re-activates VS Code, types the response,
and presses Enter. Which responses appear is context-aware: rules match against
Claude's *last message* (cached from the `Stop` hook), with a Default set shown
when nothing matches.

This is Claude-Code-specific by design: the "previous message" comes from the
Claude Code hook/transcript, not from screen-scraping, which keeps it reliable.

## UX flow

1. User is typing to Claude in VS Code's integrated terminal; mouse is nearby.
2. **Press MB5** → the low-level mouse hook intercepts that press (only when VS
   Code is the foreground window and the feature is enabled), captures the
   foreground window handle, and shows the palette at the cursor.
3. Palette shows the relevant canned responses (see *Rule model*).
4. **Left-click a response** → palette closes → VS Code is re-activated → the
   response text is typed → **Enter** is pressed. Done.

**Two mouse actions, no keyboard, no re-clicking the text box** — focus is
restored to the captured window automatically (the same
`SetForegroundWindow`-right-after-our-click approach the alert box already uses).

**Dismiss without choosing:** click anywhere off the palette (it auto-closes on
focus loss) or press MB5 again. An accidental MB5 types nothing.

**Trigger gating:** the MB5 press is only intercepted — and the palette only
shown — when VS Code is the foreground window AND the feature is enabled.
Everywhere else, MB5 passes through and behaves normally. Because the hook
*swallows* the intercepted press, VS Code never sees it, so there is no conflict
with any VS Code mapping on that button (and the side buttons already do nothing
in the terminal pane).

## Rule / data model

- **Default set** — the responses shown when no rule matches (e.g.
  `"sounds good"`, `"approved"`).
- **Rules** — each rule has:
  - `when_contains`: a phrase to look for in Claude's last message.
  - `responses`: the list of canned responses to surface when it matches.
- **Matching semantics:**
  - Case-insensitive **substring** ("contains") match against the cached last
    message.
  - Every rule whose `when_contains` matches contributes its `responses`, unioned
    in rule order and de-duplicated.
  - **If no rule matches → show the Default set.** The Default set is the
    fallback, not always appended.
- The button (`mb4`/`mb5`), the Default set, and the rules are all editable in
  the tray panel's **Quick Replies** drawer (see *Management UI*).

## Components

### `crates/foreground`
- New `type_text(hwnd, text, press_enter)`:
  - `SetForegroundWindow(captured hwnd)` to restore focus to the window that was
    active when MB5 was pressed.
  - `SendInput` with `KEYEVENTF_UNICODE`, one Unicode char at a time, for the
    response text. Does **not** touch the clipboard.
  - If `press_enter`, follow with a `VK_RETURN` tap (reuse the existing `tap_key`).
  - Allowed to `SetForegroundWindow` because it fires right after the user clicked
    our palette (our process holds the last-input privilege) — same rationale as
    `exit_fullscreen`.
- New `is_vscode_foreground()` predicate reusing the existing "matching VS Code
  window?" detection logic. Pure-where-possible; Win32 glue is `#[cfg(windows)]`.

### Global mouse hook (in the daemon, `app/src-tauri`)
- A `WH_MOUSE_LL` low-level mouse hook installed at daemon startup, running on a
  dedicated thread with its own message loop (required for LL hooks).
- On the configured XBUTTON **down** (`XBUTTON1` = MB4, `XBUTTON2` = MB5):
  - If the feature is enabled AND VS Code is the foreground window: capture the
    foreground `hwnd`, signal the main thread to show the palette, and **return 1
    to swallow** the event. Also swallow the matching XBUTTON **up** so VS Code
    never receives a dangling release.
  - Otherwise: pass through via `CallNextHookEx`.
- The callback must return quickly (LL-hook requirement); the VS Code foreground
  check is cheap and MB5 presses are rare.

### Palette window
- Reuses the existing cursor-positioned WebView presentation infrastructure
  (`presenter.rs` + `app/src/render.ts`) in a new "palette" mode that renders a
  vertical list of response buttons and sends the chosen text back to the daemon.
- Closes on selection or focus loss.

### Last-message cache
- The `Stop` hook already runs `mouse-alerts-hook.exe`. Extend it to populate the
  request with Claude's last message — preferring the `last_assistant_message`
  field on the Stop payload, falling back to reading the last assistant message
  from `transcript_path` if that field is absent.
- The daemon caches this text in `AppState`. The MB5 palette path reads the cache
  to choose which responses to show. (The MB5 path is local to the daemon and does
  not go over the pipe.)

### Settings drawer (Management UI)
- A new **Quick Replies** drawer in the tray settings panel
  (`settings_window.rs` + `app/src/settings-ui.ts`), laid out as **cards**:
  - A **Default** card listing the default responses (each with a remove control +
    an "add response" control).
  - One **card per rule**: a `when message contains: [____]` field on top, its
    responses listed below (add/remove each), and a delete-rule control.
  - An **"+ Add rule"** button.
- No TOML editing. Rules are expected to be set up rarely (interaction patterns
  with a given model/workflow are stable over time), so the priority is a quick,
  friendly editor over power-user density.

## Config (`classify::Config`)

```toml
[quick_reply]
enabled = true
button  = "mb5"          # or "mb4"
default = ["sounds good", "approved"]

[[quick_reply.rule]]
when_contains = "Subagent-Driven"
responses     = ["1. Subagent"]
```

- Casing follows the existing convention: snake_case in `config.toml` /
  `set_setting`; camelCase in `get_settings` JSON / the frontend.

## Edge cases & limitations

- **Multiple Claude windows:** the cached last message is the *most-recently-
  finished* turn globally. Matching it to the *specific* focused terminal is fuzzy
  — the same limitation the app's existing window-matching logic has. Accepted for
  v1; can be refined later by keying the cache on project and matching the focused
  VS Code window's project.
- **`last_assistant_message` availability:** if Claude Code's Stop payload does not
  include it, the hook falls back to reading `transcript_path`. The exact field
  availability is verified during implementation.
- **Focus restoration to the inner control:** Windows normally restores focus to
  the inner control (the terminal/chat input) when a window is reactivated; this is
  verified by running, since input synthesis cannot be unit-tested.

## Protocol change

- Add one optional field to `protocol::Request` to carry the last message text
  (default empty). Notification box rendering is unchanged.

## Testing

- **Unit-tested (pure logic):**
  - Rule matching → resolved response list (substring match, union/de-dup,
    Default fallback).
  - `Config` (de)serialization of the `quick_reply` section, including round-trip.
  - Trigger-button parsing (`"mb4"`/`"mb5"` ↔ XBUTTON).
  - Frontend card editor behavior (Vitest).
- **Verified by running** (input synthesis can't be unit-tested, per repo notes):
  - MB5 swallow + foreground gating (does nothing outside VS Code).
  - Foreground/focus restoration to the captured window.
  - Unicode typing + Enter landing in the terminal.
  - Context-aware response selection end-to-end (trigger a turn, press MB5).
