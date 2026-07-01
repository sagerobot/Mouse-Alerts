# Sound Settings Reorg — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/sound-settings-reorg`

## Goal

Make the alert sound controls **discoverable**. They already work end-to-end
(volume, four synthesized chimes, only-when-away, preview) but are buried inside
the collapsible **"Attention"** drawer next to unrelated notification-suppression
settings — so users can't find where to change the volume or tone.

This is a **frontend layout reorg only**. No new behavior, no backend changes:
every config key already exists and is wired (`sound_enabled`, `sound_volume`,
`sound_chime`, `sound_only_when_away`). See the alert-polish spec
(`2026-07-01-alert-polish-design.md` §6) for the current sound implementation.

## Decisions (from brainstorming)

| Area | Decision |
|---|---|
| Volume | Moves **out of the drawer** to the **command center** (top of panel), directly beneath the existing `Sound` on/off master toggle. Always visible. |
| Volume enable-state | Greyed/disabled when `Sound` is off (reusing the existing `setGameModeLock`/`setSpotifyLock` disable pattern via a new `setSoundLock`). |
| Sound drawer | A new dedicated **"Sound"** drawer for *what it sounds like*: Chime selector + ▶ Preview + "Only play when I'm away". |
| "No tone in VS Code" | **Already exists** as `sound_only_when_away` — `should_play_sound` suppresses the sound when the foreground is this project's VS Code window (`is_matching_vscode`). Not a new setting; just moved into the Sound drawer, reworded for clarity. |
| Attention drawer | Keeps only **"Silence during background tasks"** (`suppress_on_background_tasks`) — a notification-suppression concept, not a sound one. A one-item drawer is acceptable; leave it in place (not folded into General). |
| Master `Sound` toggle | Stays in the command center (it's a master switch). |
| Backend | **No changes.** Config, `apply_setting`, `get_settings`, and the `ma://show` payload are untouched. |

## Non-goals (YAGNI / deferred)

- **New chimes / per-kind tones / danger sound.** Palette stays the current four
  (Chime / Soft / Ping / Marimba). Explicitly a future increment.
- **Custom / bundled audio files.** Still deferred (per alert-polish spec).
- **Auto-preview on volume change.** The volume slider does not play a sound on
  drag; the ▶ Preview button (in the Sound drawer) is the way to hear it.
- **Renaming/merging the Attention drawer.** Left as-is minus the sound items.

---

## 1. Command center — add Volume

`app/src/settings-ui.ts`, `buildPanel()` — the `.sp-cc` block currently holds three
rows: `Alerts Active` (master), `Sound` (toggle), `Hide in VS Code` (toggle).

- Insert a **Volume slider** row immediately **after** the `Sound` toggle row,
  still inside `.sp-cc`. Reuse the existing slider control markup:
  `<input type="range" class="sp-slider" data-setting="sound_volume"
  data-type="slider" min="0" max="1" step="0.05">` with a `Volume` label +
  `TIPS.volume` info marker.
- The slider is bound generically by `settings.ts` (same `data-setting`/`data-type`
  path as the existing `text_scale` and old `sound_volume` sliders) — no new binding
  code, and `reflect()` already sets its value via the location-agnostic selector
  `.sp-slider[data-setting="sound_volume"]`.

## 2. Volume enable/disable lock

The volume slider is meaningless when `Sound` is off, so grey it out — mirroring the
game-mode lock.

- Add `setSoundLock(panel, disabled)` to `settings-ui.ts` (next to
  `setGameModeLock`/`setSpotifyLock`): toggles the `disabled` attribute on the
  `sound_volume` slider and the `sp-row-disabled` class on its `.sp-row`. Pure DOM,
  unit-testable.
- Call it from `settings.ts`:
  - In `reflect(s)` — `setSoundLock(panel, !s.soundEnabled)`.
  - In the `.sp-toggle` click handler — when `toggle.dataset.setting === "sound_enabled"`,
    call `setSoundLock(panel, !on)` (alongside the existing game_mode/pause handling).
- The click handler already early-returns on a `disabled` toggle; for the slider,
  the `disabled` attribute on `<input type="range">` blocks interaction natively, and
  CSS `sp-row-disabled` dims it. Confirm the slider `input` listener path also
  respects it (a disabled range input emits no `input` events, so no extra guard
  needed).

## 3. New "Sound" drawer

Add a new entry to the `DRAWERS` array (placed near the top — e.g. right after
`Appearance`), body =
- `Chime` select (`data-setting="sound_chime"`) with the four options
  (Chime / Soft / Ping / Marimba) — moved verbatim from the Attention drawer.
- `▶ Preview chime` button (`data-action="preview_chime"`) — moved verbatim; its
  handler in `settings.ts` reads the volume via `[data-setting="sound_volume"]`
  (now in the command center) and the chime select, so it keeps working unchanged.
- `Only play when I'm away` toggle (`sound_only_when_away`) — moved from Attention.
  Reword its label/tip slightly to convey the "stays quiet while I'm in this
  project's VS Code" meaning (tip already says this; keep it accurate).

## 4. Attention drawer — remove the sound items

The Attention drawer loses Volume, Chime, Preview, and "Only play when I'm away",
leaving only **"Silence during background tasks"** (`suppress_on_background_tasks`).

## Data flow

Unchanged. Settings persist via `set_setting` (camelCase→snake_case already handled)
and reach the box via the existing `ma://show` payload. Sound settings read on the
next alert / on preview (no live push needed) — same as today.

## Testing

**Frontend (Vitest), `app/src/settings-ui.test.ts` + `settings.test.ts`:**
- Command center (`.sp-cc`) contains the `sound_volume` slider.
- A drawer titled **"Sound"** exists and contains the `sound_chime` select, the
  `preview_chime` action button, and the `sound_only_when_away` toggle.
- The **"Attention"** drawer no longer contains `sound_volume` / `sound_chime` /
  `sound_only_when_away`, and still contains `suppress_on_background_tasks`.
- `setSoundLock(panel, true)` disables the volume slider + adds `sp-row-disabled`;
  `setSoundLock(panel, false)` re-enables it.
- `reflect()` applies the sound lock from `soundEnabled` (extend the existing
  reflect test / mock).

**Rust:** none (no backend change). Existing `cargo test` must still pass untouched.

**Manual (tauri dev):** open the panel — Volume visible at top under Sound; toggling
Sound off greys the slider; the new Sound drawer changes/previews the chime; sound
still fires on a real/`trigger-alert.ps1` alert.

## Affected files

- `app/src/settings-ui.ts` — Volume row into `.sp-cc`; new "Sound" drawer; strip
  sound items from "Attention"; add `setSoundLock`.
- `app/src/settings.ts` — call `setSoundLock` in `reflect()` and on the
  `sound_enabled` toggle. (Preview + reflect selectors unchanged.)
- `app/src/settings.css` — style the command-center Volume row and its disabled
  state (reuse `sp-row` / `sp-row-disabled`; ensure a slider reads well inside
  `.sp-cc`).
- `app/src/settings-ui.test.ts` / `app/src/settings.test.ts` — the assertions above.

## Open questions / risks

- **Command-center slider styling:** `.sp-cc` rows are currently label+toggle;
  a range input needs to sit cleanly there. Low risk — verify live.
- **Rebuild required to see it:** per CLAUDE.md the daemon runs from
  `target/release/app.exe`; the panel change only appears after
  `cd app && npx tauri build --no-bundle` and relaunch (stop the running `app`
  process first).
