# Tray settings panel restyle — neon card UI with sub-page navigation

**Date:** 2026-07-03
**Status:** Approved design
**Supersedes:** the accordion-drawer layout in the tray panel (the pinned "settings panel IA
overhaul"); the interim 440→600 height bump.

## Goal

Restyle the tray settings panel to match the approved dark-neon mockup: a header with a status
pill, a glowing "Alerts" hero card, per-control cards with colorful icons, a custom Game Mode
power switch, a navigation list to section pages, and a red Quit card. At the same time, replace
the cramped accordion drawers with iOS-style sub-page navigation.

## Decisions (agreed with the user)

1. **Sub-page navigation** — section rows navigate to dedicated pages with a `‹ Back` header;
   accordions are removed entirely.
2. **Five sections** (consolidated from seven drawers):
   - **Appearance** — theme swatches, preview test alert, text size, reduce motion,
     theme-faithful colors
   - **Sound** — chime selector, preview chime, only-play-when-away
   - **Focus** — silence during background tasks (was Attention) + pause media, exit
     fullscreen, keep Spotify playing, answer questions from the box (was Media)
   - **Quick Replies** — enable, trigger button, rules editor mount, AI toggle / "Open AI
     settings…"
   - **General** — Claude Code hook setup/status, launch at login, **updates (absorbed from
     the Updates drawer)**, Edit config…
3. **Theming: shared structure, per-theme skins.** The card layout/markup is the same for all
   themes; the mockup's neon palette becomes the **default** theme's skin. Existing themes
   (glass, brutal, terminal, panel, vscode, claude) keep overriding tokens as today.
4. **Status pill is purely indicative** — no dropdown chevron. Text shows the live session
   count from `get_status` (`Listening` / `N Claude Code instances`, green dot), except while
   paused: `Paused` (grey dot) always wins so the pill never contradicts the paused state.
   (Amended post-review at the user's request — the count was briefly tooltip-only.)

## Home view layout (top → bottom)

1. **Header** — logo in a rounded glowing tile, "Mouse Alerts" title, status pill right-aligned.
2. **Alerts hero card** — large green-glow card: outlined bell icon, "Alerts" headline, live
   subtitle ("All alerts are active" / "Alerts are paused"), big toggle. This is the existing
   `data-action="pause"` master restyled; paused state greys the glow and swaps the subtitle.
3. **Control cards** (one rounded card each, colored icon tile on the left):
   - **Sound** (purple speaker) — `sound_enabled` toggle
   - **Volume** (purple waveform) — `sound_volume` slider + live `%` readout; card dims when
     Sound is off (existing `setSoundLock`)
   - **Hide in VS Code** (VS Code blue logo) — `suppress_in_vscode` toggle
   - **Game Mode** (orange gamepad) — custom angular neon power switch (pure CSS: clip-path
     shape, power glyph, hazard chevrons, orange glow when on) bound to `game_mode`
4. **Nav list card** — five rows (icon + name + `›`): Appearance, Sound, Focus, Quick Replies,
   General.
5. **Quit card** — red-tinted, power icon, "Quit Mouse Alerts" (`data-action="quit"`).

The ⓘ hover-info markers (native `title` tooltips) are kept on every row. The tray-pointing
tail (`.sp-tail`) is kept.

**Window size:** the home view outgrows 600px; the fixed window becomes **340×720**
(`tauri.conf.json`, embedded at build time — needs a Tauri rebuild). If home still overflows on
a small work area it scrolls, but the design target is no scrolling on home.

## Section pages

Each page fills the panel and slides in over home. Page header: `‹ Back` button + section title.
Contents are the current drawer bodies, restyled as cards/rows (same `data-setting` controls,
same mounts: `data-qr-mount`, `data-ai-mount`, `data-updates-mount`, `data-hook-mount`).
Game-mode lock continues to dim pause/exit-fullscreen rows (now on the Focus page) via the
existing `setGameModeLock`; `setSpotifyLock` likewise.

## Icons & color system

- **Icons:** inline SVGs emitted by `settings-ui.ts` helpers (no assets, no emoji),
  `currentColor`-driven, ~10 total: bell, speaker, waveform, VS Code mark, gamepad, palette,
  crosshair/target (Focus), chat bubble (Quick Replies), gear (General), power. Each sits in a
  rounded-square tile softly glowing its own color.
- **New tokens** in `theme.css` beside the existing `--sp-*` set:
  - Structural: `--sp-card`, `--sp-card-border`; base `--sp-bg/--sp-fg/--sp-border` retuned to
    the neon default (near-black base ~`#141420`, cards a step lighter).
  - Semantic accents (theme-overridable): `--sp-ok` (green — hero, pill), `--sp-media`
    (purple), `--sp-code` (blue), `--sp-game` (orange), `--sp-danger` (red — quit).
  - Glows derived via `color-mix` in `box-shadow`/`drop-shadow`.
- **Per-theme skins:** each theme block may override the semantic tokens (or inherit — defaults
  must sit acceptably on any dark base). Glass keeps blur + translucent cards; terminal maps
  accents onto phosphor green; brutal gets flat squared thick-border cards; vscode/claude keep
  base+accent.
- **Reduce motion:** glows render static; view-slide becomes an instant swap.
- **Side effect:** the AI settings & benchmark window shares base `--sp-*` tokens, so it
  inherits the new palette but NOT the card structure (structural restyle there is a follow-up,
  out of scope).

## Navigation implementation

- `buildPanel()` renders **home + all five pages** into one container up front. Pages are
  absolutely positioned, full-panel; `data-view` on the panel root names the active view.
- `navigateTo(panel, name)` / `goBack(panel)` — a small exported pure-DOM module; forward
  slides in from the right (~200ms `transform`), back slides out. Unit-tested like
  `setGameModeLock`.
- **Bindings unchanged:** because everything is pre-rendered, `settings.ts`'s one-pass generic
  `data-setting`/`data-type` binding and the four dynamic mounts mount once at startup and
  never re-mount on navigation (async state — update checks, hook status — is preserved).
- **Deleted:** `.sp-drawer` markup and open/close handling, the `max-height: 2400px` animation
  cap hack.
- **Lifecycle:** when the panel window hides, reset to home; every open starts at top level.
- **Esc** on a section page goes back (best-effort keydown); Esc on home does nothing (panel
  already closes on blur).
- **No new config keys.** No Rust changes except the window size in `tauri.conf.json`.

## Small behaviors

- Volume slider gains a sibling `%` readout updated on `input`.
- Hero subtitle + status pill react to the existing `data-paused` attribute (CSS/text swap
  only, no new state).

## Testing

- **Vitest:** builder emits home + 5 pages with every `data-setting` control present exactly
  once; nav rows wired; `navigateTo`/`goBack` class toggling + reset-on-hide; the three lock
  helpers still find their targets; volume readout updates; paused state swaps subtitle/pill.
  Rewrite drawer-based assertions in `settings-ui.test.ts`.
- `npx tsc --noEmit` + `npx vitest run` clean.
- **Manual:** `tauri dev` to tune the neon palette live (CSS values are starting points, same
  workflow as the alert-polish cycle); check all 7 theme skins for legibility; real
  `npx tauri build --no-bundle` + relaunch; clear the WebView2 cache if the old UI shows.

## Out of scope

- Restyling the AI window's structure (palette shift only, via shared tokens).
- Any new behavior behind the status pill (snooze menu etc.).
- Alert-box changes — this is panel-only.
