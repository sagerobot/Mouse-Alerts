# Alert Polish — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/alert-polish`

## Goal

A cohesive visual + copy polish pass on the alert box, plus two audio-settings
additions, to make Mouse Alerts feel finished for a 1.0 worth sharing. Six pieces:
color rebalance, wording, question-option styling, two new themes + a
colorful/faithful toggle, and alert-sound controls (volume + chime).

See the roadmap memory: this is the "visual + copy polish" item of the 1.0 plan.

## Decisions (from brainstorming)

| Area | Decision |
|---|---|
| Color roles | **Peacock** = pulsing glow + border + title band. **Category** = type pill + icon + Approve. No peacock → glow/border/band fall back to the category color. |
| Wording | Notification: pill `WAITING`, headline "Waiting for you". Question: pill `QUESTION`, headline "Claude has a question". Approvals unchanged. |
| Danger | **Unchanged** (rotating red/amber beacon; band keeps its ambient tint). |
| Question options | Render each option as a **card** (bold label + muted description). Click-to-**answer** is OUT (separate spike). |
| Themes | Add **VS Code** (Claude-Code-in-terminal look) and **Claude** (warm desktop-app look). |
| Colorful/faithful | A setting: *Colorful* = per-type category colors; *Faithful* = collapse pill/Approve to the theme accent. Peacock glow always on. |
| Alert sound | Volume slider + chime selector (3–4 **synthesized** chimes) + ▶ preview, in the Attention drawer. |

## Non-goals (YAGNI / deferred)

- **Click-to-answer a Question from the box (part B).** Research (2026-07-01,
  claude-code-guide) found **no documented** way for a `PermissionRequest` hook to
  return a chosen AskUserQuestion answer. Two unproven paths exist — (a) the hook's
  `updatedInput.answers` (documented for the Agent SDK's `canUseTool`, *not* for
  hooks) and (b) synthesizing terminal keystrokes (the picker accepts "enter a
  number"; keystroke model otherwise undocumented and version-fragile). Both need an
  empirical spike first. This spec ships the **styling** of options only; the
  interactive answer is its own future feature gated on that spike.
- **Bundled audio files for chimes.** The current chime is synthesized with Web
  Audio (`app/src/sound.ts`); chime variants stay synthesized (no asset bundling,
  lighter, and volume is a trivial gain multiplier). Bundled files can come later.
- **Multi-question / multiSelect card layout.** AskUserQuestion can carry multiple
  questions; the box today shows one question + its options. This spec styles the
  common single-question case; multiple-question rendering stays as-is.
- **The "works best with Peacock + VS Code" onboarding note** belongs to the
  separate onboarding roadmap item, not this spec.

---

## 1. Color roles — peacock vs category

Today the **category** color (`--cat`) drives the border, the pulsing glow, the
type pill, and the Approve button, while **peacock** (`--peacock`) only faintly
tints the title band. Rebalance so each color has one clear job:

- **Ambient = "whose project"** → glow + border + title band.
- **Category = "what kind"** → type pill + its icon + Approve fill.

Introduce a single CSS variable `--ambient` set by the frontend to the peacock
color when the project has one, else falling back to the category color:
`render.ts` sets `--ambient: <peacockColor>` inline when `peacockColor` is present;
otherwise CSS defaults `--ambient: var(--cat)`. The border, `ma-pulse` glow
(normal + reduced-motion static glow), and `.ma-band` background/border all switch
from `--cat`/`--peacock` to `--ambient`. The type pill, `.ma-chip-icon`, and
`.ma-btn-allow` keep `--cat`. (Danger keeps its own red/amber ring; the band still
uses `--ambient`.)

Result: peacock-configured projects glow in their color; projects without one still
get a vivid category-colored beacon (today's behavior), never a dull gray.

## 2. Wording

In `render.ts`:
- `CATEGORY_LABELS`: `wait` → "Waiting" (was "Wait"), `ask` → "Question" (was
  "Ask"). (The pill is uppercased by CSS, so these render `WAITING` / `QUESTION`.)
- `glanceLine`: notification default → "Waiting for you" (was "Claude is waiting");
  question default → "Claude has a question" (was "…for you").
- Because the **Stop-hook notification** currently arrives with a summary like
  "Claude is waiting for you", the notification headline must read "Waiting for
  you" regardless — so the server's notification summary for that nudge is trimmed
  (emptied or set to "Waiting for you") so the box copy shows. Question summary is
  the real question text and is left as-is (only the *fallback* changes).
- Approval headlines (e.g. "Run npm test", "Edit auth.rs") unchanged.

## 3. Danger — unchanged

No changes to the danger beacon (rotating red/amber gradient border + armed
Approve). It already leaves the band tint intact; with §1 the band now uses
`--ambient`, so a dangerous action still shows *whose* project up top while the ring
stays unmistakably red.

## 4. Question options as cards (part A)

Today a question's options arrive as a newline-joined string in `detail` (labels
only) and render as one `<pre class="ma-detail">`. Change:

- **Payload:** add an optional structured `options` field —
  `options?: { label: string; description: string }[]` — to the protocol/payload.
  The hook parses `tool_input.questions[0].options` (label + description) and the
  server forwards them. Backward-compatible: when `options` is absent, the box falls
  back to today's `detail` rendering.
- **Render:** for `kind === "question"` with `options`, render a list of
  `.ma-option` cards, each a bold `.ma-option-label` over a muted
  `.ma-option-desc`. Non-interactive in this spec (styling only).
- Theme blocks style `.ma-option` to match (subtle bordered rows).

## 5. Themes + colorful/faithful toggle

### New themes (additive `[data-theme="…"]` blocks in `theme.css`)
- **`vscode`** — Claude-Code-in-terminal look: solid `#1e1e1e` surface, muted
  `#cccccc` text, a **prominent peacock-tinted title band** (higher opacity than
  default, echoing the VS Code status bar), thin `~1px` border, small radius, muted
  coral/amber accents, monospace detail. Distinct from the existing green CRT
  `terminal` theme.
- **`claude`** — warm desktop-app look: warm charcoal surface, warm off-white text,
  Claude coral (`~#D97757`) accent, rounded corners, clean sans, generous spacing.

Register both in the panel: add `vscode`/`claude` to `THEMES` + `THEME_LABEL` in
`app/src/settings-ui.ts` (swatch previews `sp-prev-vscode` / `sp-prev-claude` in
`settings.css`). Follow the existing theme convention (scope `.ma-box` overrides
`:not(.ma-danger)` so the danger beacon survives).

### Colorful ↔ theme-faithful toggle
- New config `theme_faithful: bool` (default `false` = colorful). Appearance-drawer
  toggle. Frontend key `themeFaithful`.
- When on, the box root gets `data-faithful="1"`. CSS: under `[data-faithful="1"]`,
  the type pill + Approve use the **theme accent** (a per-theme `--accent` var)
  instead of `--cat`. The `--ambient` glow/band is **unaffected** (project identity
  stays on regardless).
- Flows to the box like theme/textScale: included in the `ma://show` payload and in
  the live `ma://settings` event; `main.ts applySettings` toggles the attribute.

## 6. Alert sound — volume + chime

`app/src/sound.ts` currently plays a fixed synthesized two-note chime. Generalize:

- **Chimes (synthesized variants):** `playChime(chime, volume)` selects among 3–4
  built-in patterns — e.g. **Chime** (current two-note A5→D6), **Soft** (gentle low
  sine), **Ping** (single high sine), **Marimba** (quick-decay triangle arpeggio).
  Each is a small oscillator recipe; no assets.
- **Volume:** `volume` (0..1) multiplies each recipe's peak gain.
- **Config:** `sound_volume: f64` (default `0.6`) and `sound_chime: String`
  (default `"chime"`). Frontend keys `soundVolume`, `soundChime`.
- **Payload:** `ma://show` already carries `playSound`; add `soundChime` +
  `soundVolume` so `main.ts` calls `playChime(payload.soundChime, payload.soundVolume)`.
- **Panel (Attention drawer, `settings-ui.ts`):** a volume **slider**
  (`data-setting="sound_volume"`) and a chime **select**
  (`data-setting="sound_chime"`) with a **▶ preview** button
  (`data-action="preview_chime"`) that calls a small preview path (play the selected
  chime at the current volume — either a tiny `preview_chime` invoke that emits to
  the box, or play directly in the settings webview). Volume applies to preview +
  real alerts.

---

## Config additions (`classify::Config`)

snake_case in `config.toml` / `set_setting`; camelCase in `get_settings` / frontend.

| snake_case | type | default | frontend |
|---|---|---|---|
| `theme_faithful` | bool | `false` | `themeFaithful` |
| `sound_volume` | f64 | `0.6` | `soundVolume` |
| `sound_chime` | String | `"chime"` | `soundChime` |

Wire through `apply_setting`, `get_settings`, and the payload builder (server) the
same way existing keys are. `theme` already exists (add the two new values to the
frontend swatch list only — no backend enum to extend, theme is a free string).

## Data flow

Unchanged architecture. Settings reach the box two ways, both already in place:
1. **Per-alert** — the server builds the `ma://show` payload from `Config`; extend
   it with `theme_faithful`, `sound_chime`, `sound_volume`, and the question
   `options`.
2. **Live** — `set_setting` emits `ma://settings` to the box for instant preview of
   theme/textScale/reduceMotion; extend it to also carry `theme_faithful` so the
   toggle live-applies (sound settings don't need live push — they read on next
   alert / preview).

## Testing

- **Frontend (Vitest)** — the pure/DOM pieces:
  - `render.ts`: `glanceLine` new defaults; `CATEGORY_LABELS` new labels; question
    `options` → cards (label/description present, correct count); `--ambient`
    fallback (peacock present → uses it; absent → falls back to `--cat`);
    `data-faithful` gating attribute set.
  - `sound.ts`: `playChime` selects a recipe by name and applies volume (assert on
    the chosen recipe / that volume 0 is silent) — mock `AudioContext`.
  - `settings-ui.ts`: Attention drawer has the volume slider + chime select +
    preview button; theme list includes `vscode`/`claude`.
- **Rust (cargo test)** — `apply_setting` handles the three new keys; `get_settings`
  JSON includes them with correct casing/defaults; the hook's AskUserQuestion parse
  yields structured `options` (label + description).
- **Manual (tauri dev)** — the real look: peacock glow, both themes, the
  colorful/faithful toggle, and each chime at different volumes. CSS/audio feel can
  only be judged live (this project's norm).

## Affected files

- `app/src/render.ts` — `--ambient`, wording, question option cards, `data-faithful`.
- `app/src/theme.css` — `--ambient` rebalance, `.ma-option` cards, `vscode`/`claude`
  themes, `[data-faithful]` accent override, per-theme `--accent`.
- `app/src/sound.ts` — `playChime(chime, volume)` with synthesized variants.
- `app/src/main.ts` — pass `soundChime`/`soundVolume` to `playChime`; apply
  `themeFaithful` in `applySettings`.
- `app/src/settings-ui.ts` + `settings.ts` + `settings.css` — theme swatches
  (vscode/claude), colorful/faithful toggle, volume slider, chime select + preview.
- `crates/classify` (`Config`) — `theme_faithful`, `sound_volume`, `sound_chime`.
- `crates/protocol` + `crates/hook` + `crates/server` — structured question
  `options` (label+description) on the wire; payload carries the new settings.
- `app/src-tauri/src/settings_window.rs` — `apply_setting` / `get_settings` for the
  three new keys; possibly a `preview_chime` command.

## Open questions / risks

- **Chime preview path:** simplest is to play the chime directly in the settings
  webview (it has audio); alternatively a `preview_chime` command emits to the box
  window. Pick the settings-webview path unless it can't produce audio.
- **Arbitrary peacock colors** driving a prominent glow/band could clash on some
  themes; the `--ambient` fallback and per-theme band opacity should keep it
  readable, but verify live with a few peacock colors.
- **Question `options` threading** touches protocol + hook + server; keep it
  backward-compatible (fallback to `detail`) so a missing field never breaks the box.
