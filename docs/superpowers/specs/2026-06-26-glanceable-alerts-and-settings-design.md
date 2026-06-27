# Glanceable Alerts + Theme System + Tray Settings Window — Design

**Date:** 2026-06-26
**Branch:** `feat/attention-visuals`
**Status:** Approved design, pending implementation

## 1. Purpose & goals

Mouse Alerts pops a box under the cursor when Claude Code needs attention. This redesign serves three user goals:

1. **Faster, more focused development while casually using the PC** — the alert is a re-engagement nudge that pulls the user back to a project after they've drifted off.
2. **A cursory understanding of what's happening** — one glance reconstructs "*that* project, doing *that* action," so the user context-switches back instead of forgetting.
3. **Legibility** — larger text and strong contrast; the user's eyesight is imperfect, so the alert must be readable at a glance.

The work is one coherent design delivered in **two implementation phases**:

- **Phase 1 — Glanceable alert redesign + theme system** (the daily-value win)
- **Phase 2 — Tray-anchored PIA-style settings window** (the container for themes + settings)

## 2. Current state (background)

- **Box window:** a single transparent, frameless, always-on-top Tauri window. `app/src/render.ts` builds the alert DOM, `app/src/theme.css` styles it (one hardcoded Catppuccin-Mocha dark theme with a rotating conic-gradient border), `app/src/layout.ts` sizes it, `app/src/main.ts` wires it and positions it under the cursor.
- **Alert kinds:** `approval` (Approve/Deny), `question` (read-only, answer in terminal), `notification` ("Claude is waiting").
- **Data flow:** `crates/hook` parses the Claude Code hook JSON into a `protocol::Request { kind, project, project_dir, tool, summary, detail }`, sends it over a named pipe to the daemon (`crates/server` + `app/src-tauri`), which classifies danger (`crates/classify`) and emits a frontend `Payload`.
- **Key existing facts we rely on:**
  - `Request.summary` is already Claude's own Bash `description` ("Push to origin/main"); `detail` is the command / file path / url.
  - `Request.project_dir` already carries the full cwd → we can read that project's Peacock color.
  - `classify` already produces `dangerous: bool` + `reasons: Vec<String>`.
- **Tray:** only "Test box" and "Quit". No settings UI; config lives in `%APPDATA%\mouse-alerts\config.toml` (classification patterns + `suppress_in_vscode`). Autostart is force-enabled in code.

## 3. Part A — Alert redesign (Phase 1)

### 3.1 Information hierarchy

Top to bottom, by visual weight:

1. **Header band** — the **project name** (Peacock-colored) on the left, the **action category chip** (icon + label) on the right. Full-width, tinted with the project's Peacock color.
2. **Reason chip** (danger only) — "⚠ Destructive — <reason>", placed directly under the band, **above** the glance line (matches the approved danger mockups).
3. **Glance line** — the single biggest element (~22–26px, bold): *what Claude is doing*, in plain language.
4. **Detail block** — the raw command / file path / url in a monospace, scrollable, capped block.
5. **Actions** — Approve (left) / Deny (right), always in the same positions.

### 3.2 Legibility rules (design targets)

Applied from WCAG 2.2 / Apple HIG / Material:

- **Contrast:** body text ≥ 4.5:1; large text (≥24px or ≥18.66px bold) ≥ 3:1; buttons/borders ≥ 3:1. Target AAA (7:1) for the glance line where practical. (Current `#e6e6f0` on `#1e1e2e` ≈ 13:1.)
- **Minimum sizes (primary/body text):** glance line **~22–26px**; project name **~15–17px**; buttons **~16px** text, **≥44px** tall (Apple touch-target floor). Caption/label elements — the category chip, the mono detail block, the danger reason chip — may be smaller (**11–13px**), consistent with the approved mockups and standard caption type scales; the global **text-scale** setting (Phase 2, via `--ma-text-scale`) multiplies all of them for low-vision use.
- **Never color alone** (WCAG 1.4.1): every category carries **icon + color + label**; danger carries **icon + word + motion**, not just red.
- **Hierarchy by size + weight**, not color.

### 3.3 Glance line — data source

- **Bash:** use `summary` (Claude's `description`) verbatim. Raw command → detail block.
- **Edit/Write/Read/WebFetch (no description):** synthesize from tool verb + basename of `detail`, e.g. "Edit auth.rs", "Read render.ts", "Fetch github.com". Full path/url → detail block.
- **Question:** the question text (already in `summary`); option labels → detail block.
- **Notification:** "Claude is waiting".
- **No Claude Code changes required.**

### 3.4 Action categories

Color + icon + label encode *what kind of action*. Category is derived from `tool` (and command text for git):

| Category | Trigger | Color | Icon |
|----------|---------|-------|------|
| **Git** | `Bash` whose command starts with `git ` | peach `#fab387` | branch |
| **Run** | `Bash` (any other command) | sapphire `#74c7ec` | terminal chevron |
| **Edit** | `Edit` / `Write` / `MultiEdit` / `NotebookEdit` | mauve `#cba6f7` | pencil |
| **Read** | `Read` / `Glob` / `Grep` | sky `#89dceb` | (rarely alerts) eye/doc |
| **Web** | `WebFetch` / `WebSearch` | teal `#94e2d5` | globe |
| **Ask** | `AskUserQuestion` | blue `#89b4fa` | question |
| **Wait** | Stop notification | green `#a6e3a1` | bell |
| **Tool** | any other/MCP tool (fallback) | neutral `#9399b2` | dot/box |

The category color drives: the **edge/border** (glowing ring), the **kind chip**, the **category icon**, and the **Approve button** fill.

### 3.5 Project identity — Peacock

- The **header band** is tinted with the project's [Peacock](https://marketplace.visualstudio.com/items?itemName=johnpapa.vscode-peacock) color; the project name renders in that color.
- **Source:** the daemon reads `<project_dir>/.vscode/settings.json` and resolves the color in this order:
  1. `peacock.color`
  2. `workbench.colorCustomizations["titleBar.activeBackground"]`
  3. `workbench.colorCustomizations["activityBar.background"]`
- **Fallback** (no file / no key / Peacock not installed): a neutral header tint (no project color), project name in the default foreground.
- **TO CONFIRM in implementation:** exact `peacock.color` key/format. Color is passed through to the frontend in the payload (resolved daemon-side so the webview does no filesystem I/O).
- **Three non-overlapping zones** keep signals distinct: **header band = which project** · **edge + chip + button = what action** · **red beacon + ⚠ = danger**. (We explicitly rejected a left stripe — it added a competing third color block.)

### 3.6 Danger treatment

Danger is an **overlay** that can layer on any category — it never replaces the category identity ambiguously:

- **Edge** becomes a **rotating red/amber conic-gradient "alarm beacon"** (reusing the existing rotating-gradient mechanism) + a fast red pulse.
- **⚠ reason chip** above the glance line, text from `reasons`.
- **Buttons keep their positions** (Approve left, Deny right) — no swapping (swapping caused accidental Deny clicks). On danger, **Approve renders as a dim red outline and arms after 1s** (the 1s lockout already exists); Deny stays normal.
- **Risky git** (`push --force`/`-f`, `reset --hard`, `clean -fd`, `branch -D`, `push ... +`, etc.) is classified as danger and gets the beacon; everyday git stays peach.

### 3.7 Motion

- **All non-danger alerts** breathe with a **strong, obvious pulse** (edge glow swings ~8px→32px over ~1.9s) in the category color.
- **Danger** uses the rotating red/amber beacon + a faster (~1.15s) pulse.
- For v1 the ramp is **two visual levels** (non-danger vs danger). A middle "caution" tier is a future idea (needs a classifier tier the binary `dangerous` flag doesn't yet provide).
- **`prefers-reduced-motion` and the Reduce-motion setting** disable pulse + rotation, falling back to a **static glow** per category/danger. Entrance animation falls back to a fade (already implemented).

### 3.8 Rotating gradient = edge ring only (explicit requirement)

The current implementation's conic gradient reads as the *whole window interior* rotating. The redesign must render the rotating gradient as a **thin ring at the edge only**, with the box interior fully opaque — matching the brainstorm demo (opaque box on top, gradient offset a few px behind it so only the border ring shows).

## 4. Part B — Theme system (Phase 1)

### 4.1 Architecture

- A theme is **one shared skin** (a set of CSS custom properties + a small amount of structural CSS) loaded by **both** the alert window and the settings window. Selecting a theme re-skins everything.
- Category colors, danger colors, fonts, radii, background, blur, and per-theme structural tweaks are all theme variables. The structure (header band, glance line, edge, buttons) is constant; themes restyle it.
- Selected theme persists in `config.toml` (`theme = "..."`). Both webviews read it on load and live-update when it changes (Tauri event).

### 4.2 Shipped themes (v1)

1. **Default** — Catppuccin-Mocha dark card with tinted header band (the validated base look).
2. **Glass HUD** — frosted translucent card, luminous colored edge. *Note:* true OS-level transparency/blur behind the window is more work than a CSS `backdrop-filter`; v1 may approximate with a dark translucent fill + blur where the platform allows.
3. **Brutalist** — flat, ultra-high-contrast, large bold type, solid color header bar. (Best raw legibility.)
4. **Terminal / CRT** — phosphor palette, scanline overlay, window dots, `$` prompt styling, mono command.
5. **Big icon panel** — solid category-colored left panel holding a large action icon.

## 5. Part C — Settings window (Phase 2)

### 5.1 Shape & behavior (PIA-style)

- A **second Tauri window** (`label: "settings"`): frameless, transparent, `skipTaskbar`, non-resizable, hidden until summoned, **focusable** (so it can auto-hide on blur).
- **Tray-anchored:** appears above the system tray (bottom-right of the work area, above the taskbar) with a small **tail** pointing at the tray.
- **Tray interaction:** **left-click the tray icon toggles the panel**; the panel **auto-hides when it loses focus**. A minimal right-click menu (at least Quit) remains as a fallback.
- **Theme-reactive:** the panel wears the selected theme, same as alerts.

### 5.2 Layout

- **Header:** logo + "Mouse Alerts" + a settings cog.
- **Command center** (always visible): a prominent **master Active/Pause toggle** (power ring + "Listening" status) plus quick tiles: **Pause**, **Mute**, **Test alert**, and **Theme**.
- **Collapsible drawers** (accordion; each shows a one-word state summary when closed):
  - **Appearance** — Theme picker (5 swatches) · Text size slider · Reduce motion
  - **Attention** — Sound on alert · Only when I'm away
  - **General & scope** — Launch at login · Hide while in VS Code · Advanced patterns (opens `config.toml`)
- **Footer:** Quit. (Test moved to the command center.)

### 5.3 v1 settings (built)

| Setting | Type | Backing |
|---------|------|---------|
| Master Active/Pause | runtime toggle | in-memory "paused" flag in daemon; when paused, presenter auto-defers (Ask) without showing. Not persisted (resets on restart). |
| Theme | enum | `config.toml: theme` |
| Text size | scale (e.g. 0.9–1.4) | `config.toml: text_scale`, applied as a root font-scale on the alert |
| Reduce motion | bool | `config.toml: reduce_motion` |
| Sound on alert | bool | `config.toml: sound_enabled` (bundle a short chime, play via frontend `Audio` on show) |
| Only when I'm away | bool | `config.toml: sound_only_when_away` (play only if no window is focused/foreground) |
| Launch at login | bool | autostart plugin (replace the current force-enable) + `config.toml: launch_at_login` |
| Hide while in VS Code | bool | existing `suppress_in_vscode` |
| Advanced patterns | action | open `config.toml` in the default editor |
| Test alert | action | existing test-box path |
| Quit | action | existing |

### 5.4 Persistence & commands

- Extend `classify::Config` (or a new settings struct) with the persisted keys above; load at startup, write on change.
- New Tauri commands: `get_settings`, `set_setting`, `open_config`, `trigger_test`, `set_paused`, `quit_app`. The settings webview calls these; changes that affect alerts (theme, reduce_motion, text_scale) emit an event the alert webview listens for.

## 6. Data-model changes

- **`Payload` (frontend)** gains: `category` (enum string), `dangerTier` (or keep `dangerous` + a `riskyGit` flag folded into danger), `peacockColor` (optional hex), and the synthesized `glance` line (or compute in the renderer from existing fields).
- **`classify`** gains: category derivation (incl. git/risky-git detection) — or this lives in the hook/daemon mapping layer. Risky-git patterns added to danger classification.
- **Peacock resolution** added daemon-side (reads `<project_dir>/.vscode/settings.json`).
- **`config.toml`** gains the v1 settings keys (§5.3) with sensible defaults (notably `suppress_in_vscode = false`, matching the single-laptop setup).

## 7. Implementation phases

- **Phase 1:** theme system (shared variables + 5 themes, both-window-ready) → alert redesign (hierarchy, categories, Peacock band, glance-line synthesis, danger beacon, pulse, edge-ring fix, reduced-motion). Ships standalone value.
- **Phase 2:** settings window (new window, tray toggle, positioning + tail, command center + drawers, v1 settings, persistence + commands, theme-reactive). Depends on Phase 1's theme system.

## 8. Future ideas (deferred, not built)

Timed pause (15m / 1h / until tomorrow) · auto-dismiss after N seconds (configurable) · pulse-intensity slider · configurable danger-arm-delay (stays fixed 1s) · "louder for danger" sound · auto-approve read-only · hide over fullscreen / Do-Not-Disturb · **alert history / log** · per-project enable/disable · command-center stats (alerts/projects today) · custom per-category colors · a middle "caution" motion tier · pop-out full settings window.

## 9. Testing

- **Unit:** category derivation (git vs run vs risky-git vs edit/web/ask), glance-line synthesis per tool, Peacock resolution (key precedence + fallback), config round-trip with new keys.
- **Visual/manual:** each theme on each category incl. danger; reduced-motion fallback; long project names + long commands (no clipping, detail scrolls); single-monitor placement still clamps on-screen; settings panel anchors to tray and hides on blur; theme change live-updates a visible alert.
- Keep existing tests green (hook parsing, layout sizing, theme.css read).

## 10. Open questions / to confirm during implementation

1. Exact Peacock settings key/format (`peacock.color` assumed).
2. Glass HUD: how far to push real OS transparency vs. a CSS approximation in v1.
3. Whether category derivation lives in `classify` vs. the hook/daemon mapping layer (keep `classify` pure; lean toward the daemon mapping for tool→category, with risky-git danger patterns in `classify`).
