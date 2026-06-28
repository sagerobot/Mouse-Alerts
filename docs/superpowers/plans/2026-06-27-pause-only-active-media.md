# Pause-only Active Media (SMTC) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the blind `VK_MEDIA_PLAY_PAUSE` toggle with a state-aware SMTC pause that only ever pauses the active media session (never resumes), with a default-on "Keep Spotify playing" opt-out.

**Architecture:** A pure, unit-tested Spotify-id predicate plus a `#[cfg(windows)]` WinRT helper in `crates/foreground` that asks `GlobalSystemMediaTransportControlsSessionManager` for the current session and pauses it only if it is `Playing`. A new `keep_spotify_playing` config field (default `true`) flows through the existing settings plumbing to a new toggle in the tray panel's Media drawer. `engage_alert` swaps the media-key call for the new helper; ordering (exit-fullscreen first, pause last) is unchanged.

**Tech Stack:** Rust (windows-rs 0.58 WinRT `Media::Control`), Tauri 2 daemon, `classify` Config (serde/toml), TypeScript + vanilla DOM, vitest + happy-dom.

## Global Constraints

- Spotify match is a **case-insensitive substring** of the SMTC `SourceAppUserModelId` on `"spotify"` — covers desktop `Spotify.exe` and the Store `...SpotifyMusic...` AUMID.
- The new helper is **best-effort**: every WinRT failure path does nothing and surfaces no error. **Never** fall back to a key toggle.
- Config key casing: snake_case `keep_spotify_playing` in `config.toml` / `set_setting`; camelCase `keepSpotifyPlaying` in `get_settings` JSON / frontend.
- Default for `keep_spotify_playing` is `true`.
- `engage_alert` keeps exit-fullscreen FIRST, pause LAST; both still gated by `game_mode`.
- The pause still fires only on the OK click of a Notification/Question alert (unchanged — handled by existing callers, not this plan).
- Keep all existing tests green (Rust workspace + frontend vitest) and `npx tsc --noEmit` clean.
- Commit after each task with the message in its final step.

---

## File structure
- `crates/foreground/src/lib.rs` — add `is_spotify_app_id` (pure) + `pause_active_media` (`#[cfg(windows)]`); remove `send_media_play_pause` (Task 4).
- `crates/foreground/Cargo.toml` — add `Media_Control` + `Foundation` windows features.
- `crates/classify/src/lib.rs` — `Config` gains `keep_spotify_playing: bool` (default `true`).
- `app/src-tauri/src/presenter.rs` — `engage_alert` reads `keep_spotify_playing` and calls `pause_active_media`.
- `app/src-tauri/src/settings_window.rs` — `apply_setting` + `get_settings` handle the new key.
- `app/src/settings-ui.ts` — Media-drawer toggle + `setSpotifyLock`.
- `app/src/settings.ts` — `Settings` type + `CAMEL` map + lock wiring.
- Tests: `crates/foreground/src/lib.rs` (inline), `crates/classify/src/lib.rs` (inline), `app/src/settings-ui.test.ts`.

---

## Task 1: Spotify-id predicate (pure, unit-tested)

**Files:**
- Modify: `crates/foreground/src/lib.rs`
- Test: `crates/foreground/src/lib.rs` (inline `tests` module)

**Interfaces:**
- Produces: `pub fn is_spotify_app_id(id: &str) -> bool` — case-insensitive substring match on `"spotify"`. Always compiled (not `cfg(windows)`).

- [ ] **Step 1: Write the failing test.** Find the `#[cfg(test)] mod tests` block in `crates/foreground/src/lib.rs` and add inside it:

```rust
    #[test]
    fn spotify_app_id_matches_desktop_and_store_case_insensitive() {
        assert!(is_spotify_app_id("Spotify.exe"));
        assert!(is_spotify_app_id("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(is_spotify_app_id("SPOTIFY.EXE"));
        assert!(!is_spotify_app_id("chrome.exe"));
        assert!(!is_spotify_app_id("msedge.exe"));
        assert!(!is_spotify_app_id(""));
    }
```

- [ ] **Step 2: Run it — expect FAIL.** Run: `cargo test -p foreground spotify_app_id`
  Expected: FAIL — `cannot find function is_spotify_app_id`.

- [ ] **Step 3: Implement the predicate.** In `crates/foreground/src/lib.rs`, add this near the other free functions (e.g. just above `send_media_play_pause`), at module top level (NOT inside `cfg(windows)`):

```rust
/// True if an SMTC session's `SourceAppUserModelId` belongs to Spotify — the desktop
/// `Spotify.exe` or the Store `...SpotifyMusic...!Spotify` AUMID. Case-insensitive substring
/// so it covers both without an exact-id table; pure so it is unit-tested on every platform.
pub fn is_spotify_app_id(id: &str) -> bool {
    id.to_lowercase().contains("spotify")
}
```

- [ ] **Step 4: Run it — expect PASS.** Run: `cargo test -p foreground spotify_app_id`
  Expected: PASS. Then `cargo test -p foreground` → all pass.

- [ ] **Step 5: Commit.**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): is_spotify_app_id predicate for SMTC session matching"
```

---

## Task 2: SMTC `pause_active_media` (WinRT glue)

**Files:**
- Modify: `crates/foreground/Cargo.toml`
- Modify: `crates/foreground/src/lib.rs`

**Interfaces:**
- Consumes: `is_spotify_app_id` (Task 1).
- Produces: `#[cfg(windows)] pub fn pause_active_media(keep_spotify: bool)` — pauses the current SMTC session only if it is `Playing`; skips Spotify when `keep_spotify`; never starts playback; best-effort (swallows all errors). `send_media_play_pause` still exists after this task (removed in Task 4).

- [ ] **Step 1: Add the windows features.** In `crates/foreground/Cargo.toml`, extend the `features` array under `[target.'cfg(windows)'.dependencies.windows]` to include the two WinRT namespaces (add these two lines inside the existing `features = [ ... ]` list):

```toml
    "Media_Control",
    "Foundation",
```

- [ ] **Step 2: Implement the helper.** In `crates/foreground/src/lib.rs`, add directly **below** the existing `send_media_play_pause` function (leave that function in place for now):

```rust
/// Pause the current media session, but only if it is actively `Playing`. Never starts playback
/// (unlike the `VK_MEDIA_PLAY_PAUSE` toggle). Skips the session when `keep_spotify` is true and it
/// belongs to Spotify. Best-effort: any WinRT failure (no session, denied, etc.) simply does
/// nothing — we never fall back to a blind toggle, since that toggle is the bug this replaces.
#[cfg(windows)]
pub fn pause_active_media(keep_spotify: bool) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    // Closure so `?` short-circuits to a swallowed error. `GetCurrentSession` yields no usable
    // session when nothing is registered; that surfaces as an Err here and is ignored.
    let _ = (|| -> windows::core::Result<()> {
        let manager = SessionManager::RequestAsync()?.get()?;
        let session = manager.GetCurrentSession()?;
        if keep_spotify {
            if let Ok(id) = session.SourceAppUserModelId() {
                if is_spotify_app_id(&id.to_string()) {
                    return Ok(());
                }
            }
        }
        if session.GetPlaybackInfo()?.PlaybackStatus()? == PlaybackStatus::Playing {
            session.TryPauseAsync()?.get()?;
        }
        Ok(())
    })();
}
```

- [ ] **Step 3: Build — expect SUCCESS.** Run: `cargo build -p foreground`
  Expected: compiles (the new `Media_Control`/`Foundation` features resolve `windows::Media::Control` and `IAsyncOperation::get`). If the build reports an unresolved import, confirm Step 1's feature names are spelled exactly `Media_Control` and `Foundation`.

- [ ] **Step 4: Tests still green.** Run: `cargo test -p foreground`
  Expected: PASS (Task 1's predicate tests still pass; `pause_active_media` is a `pub fn`, so no dead-code warning even while unused).

- [ ] **Step 5: Commit.**

```bash
git add crates/foreground/Cargo.toml crates/foreground/src/lib.rs
git commit -m "feat(foreground): pause_active_media — SMTC pause-only on the current session"
```

---

## Task 3: `keep_spotify_playing` config field

**Files:**
- Modify: `crates/classify/src/lib.rs`
- Test: `crates/classify/src/lib.rs` (inline `tests` module)

**Interfaces:**
- Produces: `Config.keep_spotify_playing: bool` (serde default `true`).

- [ ] **Step 1: Write the failing test.** In `crates/classify/src/lib.rs`, add to the `#[cfg(test)] mod tests` block:

```rust
    #[test]
    fn keep_spotify_playing_defaults_true_and_round_trips() {
        assert_eq!(Config::default().keep_spotify_playing, true);
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.keep_spotify_playing, true);
        let mut c = Config::default();
        c.keep_spotify_playing = false;
        let s = c.to_toml().unwrap();
        let back = Config::from_toml(&s).unwrap();
        assert_eq!(back.keep_spotify_playing, false);
    }
```

- [ ] **Step 2: Run it — expect FAIL.** Run: `cargo test -p classify keep_spotify_playing`
  Expected: FAIL — `no field keep_spotify_playing on type Config`.

- [ ] **Step 3: Add the field.** In `crates/classify/src/lib.rs`, in the `Config` struct add after the `game_mode` field (line with `pub game_mode: bool,`):

```rust
    /// Leave Spotify playing when an alert pauses media (only video/other sessions get paused).
    #[serde(default = "default_keep_spotify_playing")]
    pub keep_spotify_playing: bool,
```

- [ ] **Step 4: Add the default fn.** Next to `fn default_game_mode() -> bool { false }`, add:

```rust
fn default_keep_spotify_playing() -> bool { true }
```

- [ ] **Step 5: Add to `impl Default`.** In the `Config` struct literal inside `impl Default for Config`, add after `game_mode: default_game_mode(),`:

```rust
            keep_spotify_playing: default_keep_spotify_playing(),
```

- [ ] **Step 6: Run it — expect PASS.** Run: `cargo test -p classify keep_spotify_playing` → PASS. Then `cargo test -p classify` → all pass.

- [ ] **Step 7: Commit.**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(config): keep_spotify_playing field (default true)"
```

---

## Task 4: Backend wiring — engage uses pause-only; old toggle removed; setting plumbed

**Files:**
- Modify: `app/src-tauri/src/presenter.rs`
- Modify: `app/src-tauri/src/settings_window.rs`
- Modify: `crates/foreground/src/lib.rs` (remove `send_media_play_pause`)

**Interfaces:**
- Consumes: `foreground::pause_active_media` (Task 2), `Config.keep_spotify_playing` (Task 3).
- Produces: `engage_alert` pauses via SMTC; `set_setting "keep_spotify_playing"` persists; `get_settings` emits `keepSpotifyPlaying`.

- [ ] **Step 1: Switch `engage_alert` to the new helper.** In `app/src-tauri/src/presenter.rs`, replace the settings-snapshot tuple to also read the new field — change:

```rust
    let (pause, exit_fs, game) = {
        let st = app.state::<crate::settings_window::AppState>();
        let cfg = st.config.lock().unwrap();
        (cfg.pause_on_alert, cfg.exit_fullscreen_on_alert, cfg.game_mode)
    };
```

to:

```rust
    let (pause, exit_fs, game, keep_spotify) = {
        let st = app.state::<crate::settings_window::AppState>();
        let cfg = st.config.lock().unwrap();
        (cfg.pause_on_alert, cfg.exit_fullscreen_on_alert, cfg.game_mode, cfg.keep_spotify_playing)
    };
```

- [ ] **Step 2: Swap the pause call.** In the same function, replace:

```rust
    if pause {
        foreground::send_media_play_pause();
    }
```

with:

```rust
    if pause {
        foreground::pause_active_media(keep_spotify);
    }
```

- [ ] **Step 3: Remove the dead media-key helper.** In `crates/foreground/src/lib.rs`, delete the entire `send_media_play_pause` function and its doc comment:

```rust
/// Tap the system media play/pause key. Routed system-wide to the active media session, so it
/// pauses (or resumes) whatever is playing without needing a target window.
#[cfg(windows)]
pub fn send_media_play_pause() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_MEDIA_PLAY_PAUSE;
    unsafe { tap_key(VK_MEDIA_PLAY_PAUSE) }
}
```

(`tap_key` stays — `exit_fullscreen` still uses it.)

- [ ] **Step 4: Handle the key in `apply_setting`.** In `app/src-tauri/src/settings_window.rs`, in the `apply_setting` match add after the `game_mode` arm:

```rust
        "keep_spotify_playing"    => { if let Some(b) = value.as_bool() { cfg.keep_spotify_playing = b; } }
```

- [ ] **Step 5: Emit the key in `get_settings`.** In the same file, in the `get_settings` `json!({ ... })` add after `"gameMode": cfg.game_mode,`:

```rust
        "keepSpotifyPlaying": cfg.keep_spotify_playing,
```

- [ ] **Step 6: Build — expect SUCCESS.** Run: `cargo build -p app`
  Expected: compiles (no remaining references to `send_media_play_pause`).

- [ ] **Step 7: Full Rust tests.** Run: `cargo test` (repo root)
  Expected: all pass.

- [ ] **Step 8: Commit.**

```bash
git add app/src-tauri/src/presenter.rs app/src-tauri/src/settings_window.rs crates/foreground/src/lib.rs
git commit -m "feat(engage): pause via SMTC pause-only + plumb keep_spotify_playing; drop media-key toggle"
```

---

## Task 5: Settings panel — "Keep Spotify playing" toggle

**Files:**
- Modify: `app/src/settings-ui.ts`
- Modify: `app/src/settings.ts`
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `keepSpotifyPlaying` from `get_settings` (Task 4); `set_setting "keep_spotify_playing"`.
- Produces: a `.sp-toggle[data-setting="keep_spotify_playing"]` in the Media drawer; `export function setSpotifyLock(panel: HTMLElement, disabled: boolean): void`.

- [ ] **Step 1: Write the failing tests.** In `app/src/settings-ui.test.ts`, update the import line to include the new export and add tests to the `media action settings` describe block. Change the import at the top:

```ts
import { buildPanel, setGameModeLock, setSpotifyLock } from "./settings-ui";
```

Add inside `describe("media action settings", ...)`:

```ts
  it("renders the keep-Spotify-playing toggle in the Media drawer", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-toggle[data-setting="keep_spotify_playing"]')).toBeTruthy();
  });

  it("setSpotifyLock disables/enables the keep-Spotify toggle", () => {
    const el = buildPanel();
    const sel = '.sp-toggle[data-setting="keep_spotify_playing"]';
    setSpotifyLock(el, true);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(true);
    setSpotifyLock(el, false);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
  });
```

- [ ] **Step 2: Run — expect FAIL.** In `app/`: `npm test -- settings-ui`
  Expected: FAIL — `setSpotifyLock` is not exported / toggle not found.

- [ ] **Step 3: Add the tooltip.** In `app/src/settings-ui.ts`, add to the `TIPS` object (after the `gameMode` entry):

```ts
  keepSpotifyPlaying: "Leave Spotify playing when an alert pauses media — only a video or other player gets paused, your music keeps going. Turn off to pause Spotify too.",
```

- [ ] **Step 4: Add the row.** In the `DRAWERS` array's `Media` entry, add the Spotify row after the `exit_fullscreen_on_alert` row and before `game_mode` so it sits with the pause controls:

```ts
  { name: "Media", body:
      row("Pause media on alert", toggle("pause_on_alert"), TIPS.pauseOnAlert) +
      row("Exit fullscreen on alert", toggle("exit_fullscreen_on_alert"), TIPS.exitFullscreenOnAlert) +
      row("Keep Spotify playing", toggle("keep_spotify_playing"), TIPS.keepSpotifyPlaying) +
      row("Game mode", toggle("game_mode"), TIPS.gameMode),
  },
```

- [ ] **Step 5: Add `setSpotifyLock`.** In `app/src/settings-ui.ts`, add after the `setGameModeLock` function:

```ts
// "Keep Spotify playing" only matters while we pause on alert and game mode is off; grey it out
// (and block clicks) otherwise. Caller passes the combined condition. Pure DOM so it is testable.
export function setSpotifyLock(panel: HTMLElement, disabled: boolean): void {
  const t = panel.querySelector<HTMLElement>('.sp-toggle[data-setting="keep_spotify_playing"]');
  if (t) t.toggleAttribute("disabled", disabled);
  const rowEl = t?.closest<HTMLElement>(".sp-row");
  if (rowEl) rowEl.classList.toggle("sp-row-disabled", disabled);
}
```

- [ ] **Step 6: Run — expect PASS.** In `app/`: `npm test -- settings-ui`
  Expected: PASS.

- [ ] **Step 7: Wire the frontend state.** In `app/src/settings.ts`:

(a) Add `keepSpotifyPlaying` to the `Settings` type — change the media line to:

```ts
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
```

(b) Add the snake→camel mapping to `CAMEL` — change the media line to:

```ts
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode", keep_spotify_playing: "keepSpotifyPlaying",
```

(c) Import `setSpotifyLock` — change the import line to:

```ts
import { buildPanel, setGameModeLock, setSpotifyLock } from "./settings-ui";
```

(d) In `reflect`, after the `setGameModeLock(panel, !!s.gameMode);` line, add:

```ts
  setSpotifyLock(panel, !!s.gameMode || !s.pauseOnAlert);
```

(e) In the click handler's toggle branch, after the existing `if (toggle.dataset.setting === "game_mode") setGameModeLock(panel, on);` line, add:

```ts
    if (toggle.dataset.setting === "game_mode" || toggle.dataset.setting === "pause_on_alert") {
      const gm = panel.querySelector('.sp-toggle[data-setting="game_mode"]')?.getAttribute("aria-checked") === "true";
      const pa = panel.querySelector('.sp-toggle[data-setting="pause_on_alert"]')?.getAttribute("aria-checked") === "true";
      setSpotifyLock(panel, gm || !pa);
    }
```

- [ ] **Step 8: Tests + typecheck + build.** In `app/`: `npm test` then `npx tsc --noEmit`.
  Expected: all vitest pass; `tsc` exits 0.

- [ ] **Step 9: Commit.**

```bash
git add app/src/settings-ui.ts app/src/settings.ts app/src/settings-ui.test.ts
git commit -m "feat(settings): Keep Spotify playing toggle in the Media drawer"
```

---

## Manual verification (after all tasks)

Themes/Win32/WinRT can't be unit-tested; verify the real SMTC behavior by running the daemon.

- [ ] Rebuild the daemon with the Tauri CLI (NOT bare cargo — see CLAUDE.md): stop the running app (`Get-Process app | Stop-Process -Force`), then `cd app && npx tauri build --no-bundle`, then `Start-Process "target\release\app.exe"`.
- [ ] In the tray panel → Media drawer, confirm **Keep Spotify playing** appears under the pause controls, default **on**, greys out when **Game mode** is on or **Pause media on alert** is off.
- [ ] Fire a notification alert (`powershell -File scripts/trigger-alert.ps1 -Kind notification -Delay 7`) and click **OK** in each state:
  1. A video **playing** in a browser/player → OK **pauses** it.
  2. A video **already paused** → OK leaves it paused (no resume — the original bug).
  3. **Nothing** playing → OK does nothing (no playback starts).
  4. **Spotify** is the current playing session, toggle **on** → OK leaves it playing; toggle **off** → OK pauses it.
- [ ] Confirm exit-fullscreen (if enabled) still drops a fullscreen video to windowed before the pause, and that an ignored alert (× / auto-dismiss) still pauses nothing.

---

## Self-review notes (done during planning)

- **Spec coverage:** SMTC pause-only on current session → Tasks 1–2, used in Task 4; "never resume / no toggle fallback" → Task 2 (best-effort closure) + Task 4 (helper removed); Spotify opt-out (default on) → Tasks 1/3/4/5; unchanged trigger + exit-first/pause-last ordering → Task 4 leaves structure intact; settings UI + greying → Task 5; testing strategy → inline Rust tests + vitest + manual section.
- **Type consistency:** `is_spotify_app_id(&str)->bool`, `pause_active_media(bool)`, `Config.keep_spotify_playing`, `set_setting`/`apply_setting` key `keep_spotify_playing`, `get_settings` key `keepSpotifyPlaying`, `Settings.keepSpotifyPlaying`, `CAMEL["keep_spotify_playing"]`, and `setSpotifyLock(panel, disabled)` are spelled identically across tasks.
- **Greying logic:** `setGameModeLock` is unchanged (it locks pause + exit-fullscreen); the Spotify toggle uses the separate `setSpotifyLock` with condition `gameMode || !pauseOnAlert`, recomputed on `reflect` and whenever `game_mode`/`pause_on_alert` change — so it is not double-managed by both lock functions.
- **Build ordering:** the old `send_media_play_pause` is removed only in Task 4, in the same commit that switches its sole caller (`engage_alert`), so every intermediate commit compiles.
