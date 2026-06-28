# Pause-only active media (SMTC) — Design

**Date:** 2026-06-27
**Status:** Approved, ready for implementation plan

## Problem

On the user's OK click of a qualifying alert, the daemon "pauses" media by tapping
`VK_MEDIA_PLAY_PAUSE` (`foreground::send_media_play_pause`). That key is a blind
**toggle** with no knowledge of playback state, so it misbehaves:

- If the video is already paused, OK **starts** playback.
- If nothing is actively playing, OK can **start** whatever session the key routes to.

The user wants OK to **only ever pause, never start** playback. Additionally, when
the thing currently playing is **Spotify**, the user usually wants their music left
alone, so there should be an opt-out toggle (default on) that skips pausing Spotify.

## Goal

Replace the blind media-key toggle with a state-aware pause that:

1. Acts on the **active/current** media session only (the same session the hardware
   media key would target — Windows' most-recently-active media session).
2. **Pauses only if that session is actively `Playing`**; otherwise does nothing.
3. **Never starts playback** under any circumstance (no fallback to the old toggle).
4. Skips Spotify when the new **"Keep Spotify playing"** setting is on (default on).

Out of scope: video-vs-music classification, multi-session fan-out, resuming media
later, and any change to *when* the pause fires (still only the OK click of a
Notification/Question alert; see "Unchanged behavior").

## Approach

Use the Windows **System Media Transport Controls (SMTC)** API
(`GlobalSystemMediaTransportControlsSessionManager`) instead of synthesizing a
keystroke. SMTC exposes the current session, its playback status, its owning app
id, and a dedicated **Pause** command (distinct from the play/pause toggle), which
is exactly what "pause only if playing" requires.

The chosen scope is **active session only** (`GetCurrentSession()`): it is the
session Windows would route the media key to (most-recently-active), it matches the
user's "the last thing I interacted with" mental model, it needs no fragile
heuristics, and it is no worse than today's key for the rare wrong-target cases —
it only removes the accidental-resume bug. Spotify is identified precisely by its
`SourceAppUserModelId` rather than by guessing video-vs-music.

## Architecture

Lives in the existing **`crates/foreground`** crate, which already owns the media
helper, following that crate's established split between always-compiled pure
predicates and `#[cfg(windows)]` Win32/WinRT glue.

### `crates/foreground`

- **Pure, always compiled & unit-tested:**

  ```rust
  /// True if an SMTC session's SourceAppUserModelId belongs to Spotify
  /// (desktop `Spotify.exe` or the Store `...SpotifyMusic...` AUMID).
  /// Case-insensitive substring match on "spotify".
  pub fn is_spotify_app_id(id: &str) -> bool
  ```

  A substring match (not an exact equality) so it covers both the Win32 and Store
  app ids and is trivially extensible later; only the Spotify toggle is exposed now.

- **`#[cfg(windows)]` WinRT glue — best-effort, returns nothing:**

  ```rust
  /// Pause the current media session, but only if it is actively Playing.
  /// Never starts playback. Skips Spotify when `keep_spotify` is true.
  pub fn pause_active_media(keep_spotify: bool)
  ```

  Logic:
  1. `GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()` →
     manager. `manager.GetCurrentSession()`. If `Err`/none → **return** (do nothing).
  2. If `keep_spotify` and `is_spotify_app_id(&session.SourceAppUserModelId()?)` →
     **return**.
  3. `session.GetPlaybackInfo()?.PlaybackStatus()?` — if it equals
     `GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing`, call
     `session.TryPauseAsync()?.get()`. Otherwise → **return**.
  4. Any WinRT error at any step → swallow and do nothing. **Never** fall back to a
     toggle; a blind toggle is the bug being removed.

- **Removed:** `send_media_play_pause()` and its `VK_MEDIA_PLAY_PAUSE` import (no
  other callers after `presenter.rs` is updated).

### `crates/classify` (`Config`)

Add alongside the existing media settings:

```rust
/// Leave Spotify playing when an alert pauses media (only video/other sessions pause).
#[serde(default = "default_keep_spotify_playing")]
pub keep_spotify_playing: bool,
```

`default_keep_spotify_playing() -> bool { true }`, added to `impl Default` too.
snake_case key `keep_spotify_playing` in `config.toml` / `set_setting`; camelCase
`keepSpotifyPlaying` in `get_settings` JSON and the frontend.

### `app/src-tauri` (`presenter.rs`)

`engage_alert` keeps its structure and ordering — **exit-fullscreen FIRST, pause
LAST**, both gated by `game_mode`. Only the final step changes:

```rust
// before:
if pause { foreground::send_media_play_pause(); }
// after:
if pause { foreground::pause_active_media(keep_spotify); }
```

`keep_spotify` is read from `cfg.keep_spotify_playing` in the same settings snapshot
block that already reads `pause_on_alert` / `exit_fullscreen_on_alert` / `game_mode`.

(The CLAUDE.md note about exit-first/pause-last ordering still holds and the doc is
updated; targeting a specific SMTC session is in fact more robust than the
foreground-routed media key, but the order is preserved to minimize risk.)

### Settings UI (tray panel — Media drawer)

A new toggle **"Keep Spotify playing"** beneath "Pause on alert" in the Media
drawer, wired through `get_settings` / `set_setting` exactly like the existing media
toggles. Greyed out (disabled) when `game_mode` is on (consistent with the other
media toggles) and when `pause_on_alert` is off (it only matters while pausing).

## Unchanged behavior

- **Trigger:** still fires only on the user's **OK click** of a **Notification or
  Question** alert — never on Approval, the × close, or auto-dismiss.
- **`exit_fullscreen_on_alert`:** unchanged; still runs first.
- **`game_mode`:** still master-suppresses both pause and exit-fullscreen and greys
  the related toggles.

## Error handling

`pause_active_media` is entirely best-effort: every SMTC/WinRT failure path returns
without action and without surfacing an error to the user. The caller
(`engage_alert`) already treats engage as best-effort and defers to the terminal
regardless, so a media-pause failure never blocks the alert decision.

## Testing

- **Unit (Rust, cross-platform — always compiled):**
  - `is_spotify_app_id`: matches `"Spotify.exe"`, the Store AUMID
    (e.g. `"SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"`), and mixed case
    (`"SPOTIFY.EXE"`); rejects `"chrome.exe"`, `"msedge.exe"`, and `""`.
  - `Config`: `keep_spotify_playing` defaults to `true` and round-trips through
    `config.toml` parse/serialize (mirrors the existing `pause_on_alert` test).
- **Frontend (vitest):** the new toggle renders in the Media drawer and reflects /
  writes `keepSpotifyPlaying` (mirrors existing media-toggle tests).
- **Not unit-testable (WinRT, like the existing input synthesis):** the real SMTC
  pause. Verify manually with `scripts/trigger-alert.ps1 -Kind notification` while:
  1. a video is **playing** → OK pauses it;
  2. a video is **already paused** → OK leaves it paused (no resume);
  3. **nothing** is playing → OK does nothing;
  4. **Spotify** is the current playing session, toggle **on** → OK leaves it
     playing; toggle **off** → OK pauses it.
- All existing Rust + frontend tests stay green; `npx tsc --noEmit` clean.
