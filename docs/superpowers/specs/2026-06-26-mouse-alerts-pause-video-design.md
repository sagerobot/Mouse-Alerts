# Mouse Alerts — Pause video on terminal-bound alerts

**Date:** 2026-06-26
**Status:** Approved (design)

## Goal

When an alert sends the user to the CLI, pause their **video** so they don't miss it
playing while they answer — **without** stopping their **music**. Provide a one-click
"keep watching" escape hatch on the alert.

## Decisions (from brainstorming)

- **Trigger scope:** terminal-bound alerts only — the **notification** ("Claude is waiting")
  and **question** boxes (both say "answer in the terminal"). Approval boxes are handled in
  place at the cursor and do **not** pause.
- **Targeting:** pause the **active** media, not music. Use the Windows media-session API
  (`Windows.Media.Control`, SMTC). Take the **current** session (`GetCurrentSession`) — for
  browsers this reflects the active media (the active tab), not every playing tab. Pause it
  only if it is `Playing` **and** its source app is **not** on a configurable **music
  allowlist**. If the active session is music, or nothing is playing, do nothing.
- **Resume model:** no auto-resume. Normal resume is the user simply clicking back onto the
  video window (OS handles it). The only in-app resume is a **▶ button on the alert** meaning
  "**keep watching** — resume my video and dismiss this alert." It resumes the exact session
  we paused and defers the box to the terminal (`Decision::Ask`).
- **OK vs ▶:** existing **OK** = "I'm going to the CLI — leave the video paused." **▶** = "I'm
  staying in my video — resume it and dismiss." Both resolve the box as `Ask` (defer to
  terminal, existing non-jamming path); ▶ additionally resumes the paused session.

## Background / integration points

- `app/src-tauri/src/presenter.rs` — `TauriPresenter::present()` builds the payload (`kind`,
  `project`, `tool`, `summary`, `detail`, `dangerous`, `reasons`) and emits `ma://show`.
  This is where the pause is triggered and the `pausedVideo` flag is added.
- `app/src-tauri/src/lib.rs` — loads `config.toml` (`load_config`), constructs the presenter,
  registers Tauri command handlers and the tray. New `resume_video` command registered here.
- `app/src/render.ts` — builds the box DOM, including the OK button for notification/question
  kinds. The ▶ button is added here.
- `crates/foreground` already depends on the `windows` crate (v0.58) — the new `media` crate
  follows the same pattern.

## Architecture

### New `media` crate (Windows-only)

A small, self-contained crate wrapping SMTC. Public API:

- `pause_active_video(music_allowlist: &[String]) -> Option<String>`
  - `RequestAsync()` the `GlobalSystemMediaTransportControlsSessionManager`.
  - `GetCurrentSession()`; if `None`, return `None`.
  - Read `SourceAppUserModelId()` and `GetPlaybackInfo().PlaybackStatus()`.
  - If status is `Playing` and the app id does **not** match the allowlist
    (case-insensitive), `TryPauseAsync()` and return `Some(app_id)`. Otherwise `None`.
- `resume(app_id: &str)`
  - Re-resolve the matching session among `GetSessions()` by `SourceAppUserModelId` and
    `TryPlayAsync()`. Best-effort; no-op if not found (e.g. user already resumed).

Implementation notes:
- WinRT async ops (`IAsyncOperation`) are driven to completion with a **short timeout** on a
  **blocking thread** (`spawn_blocking` / `.get()` with a guard) so a stuck media host can
  never block the alert. Initialize the WinRT/COM apartment as required by the `windows` crate.
- Everything is **best-effort**: any error → treat as "did not pause" (`None`), so the box
  shows normally with no ▶ button. Pausing must never delay or block the alert.
- Add `windows` features: `Media_Control`, `Foundation` (plus existing `Win32_*` as needed).

### Presenter changes (`presenter.rs`)

- For `RequestKind::Notification` and `RequestKind::Question`, before emitting `ma://show`,
  call `media::pause_active_video(&music_allowlist)`.
- On `Some(app_id)`: store it in a new managed state (e.g. `PausedMedia(Mutex<Option<String>>)`)
  and set `"pausedVideo": true` in the payload JSON.
- The presenter needs the allowlist: add a `music_allowlist: Vec<String>` field to
  `TauriPresenter` (or pass an `Arc<Config>`), populated from config in `lib.rs`.

### New command (`presenter.rs` / registered in `lib.rs`)

- `resume_video(app)` — take the stored app id from `PausedMedia`, call `media::resume(&id)`,
  clear the state. Registered in the `invoke_handler` list alongside `submit_decision`,
  `box_ready`, `warm_done`.

### Frontend (`render.ts`)

- Extend `Payload` with optional `pausedVideo?: boolean`.
- In the **notification** and **question** branches, when `pausedVideo` is true, add a small
  **▶** button next to OK. Its handler:
  1. `invoke("resume_video")`
  2. `onDecision("ask")` (dismiss via the existing defer-to-terminal path).
- The ▶ button uses the **standardized button styles** from the buttons/visuals spec
  (`2026-06-26-mouse-alerts-attention-visuals-design.md`); a neutral pill with a ▶ glyph.

### Config

- Add `music_allowlist` (list of `SourceAppUserModelId` strings) to the config used by
  `load_config()`. Default:
  `["Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"]`
  (desktop + Microsoft Store Spotify). Matched case-insensitively against the session's
  source app id.

## Flow

1. Terminal-bound alert about to show → presenter calls `media::pause_active_video`.
2. Active session is a playing non-music app → paused; app id stored; `pausedVideo: true`.
3. Box renders with OK **and** ▶.
4a. User clicks **OK** (or auto-dismiss via focus-into-VS-Code / mouse-away) → `Ask`; video
    stays paused (user will resume by clicking back onto the video window themselves).
4b. User clicks **▶** → `resume_video` resumes the session, box dismisses (`Ask`); user keeps
    watching.

## Out of scope (future)

- Reminder timer / re-surfacing a deferred alert; bubble dock parking — explicitly later work.
- Auto-resume on dismiss (not wanted; clicking back onto the video resumes it naturally).
- Per-tab disambiguation beyond `GetCurrentSession` (see limitations).

## Known limitations

- Browser sessions share one source app id, so active-tab targeting relies on
  `GetCurrentSession`; `resume` re-resolves by app id (best-effort) and could, in rare cases,
  act on a different browser media session.
- A web app that plays **music** in a browser tab is treated as video unless its app id is
  added to the allowlist.

## Success criteria

- A playing video (browser/VLC/etc.) pauses when a "waiting"/question alert appears; Spotify
  music keeps playing.
- The ▶ button appears only when a video was actually paused; clicking it resumes that video
  and dismisses the alert.
- Approval boxes never pause video.
- All media calls are best-effort and time-bounded — a media-host hang never blocks or
  delays the alert.
- `music_allowlist` is configurable via `config.toml`.
