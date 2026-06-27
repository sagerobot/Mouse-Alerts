# Settings Panel Wiring + Sound (Phase 2B-ii) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the settings panel fully functional — expandable drawers with real controls bound to the Phase 2B-i commands, a live theme picker, command-center actions (pause / test / quit / mute), and a chime on alert.

**Architecture:** `settings-ui.ts` builds the panel with controls that each carry `data-setting`/`data-type`/`data-action` attributes. `settings.ts` loads current values via `get_settings`, reflects them onto the controls, and uses one delegated event listener to translate interactions into `set_setting` / `set_launch_at_login` / `set_paused` / `trigger_test` / `quit_app` / `open_config` calls (changing the theme also re-skins the panel live). Sound: the presenter computes a `playSound` flag (respecting `sound_enabled` + `sound_only_when_away` via the existing foreground detection) into the `ma://show` payload, and the alert window plays a synthesized chime.

**Tech Stack:** TypeScript + vanilla DOM (event delegation), Web Audio (synthesized chime), Rust (Tauri command/payload + the `foreground` crate), vitest + happy-dom.

## Global Constraints

- Setting keys (must match Phase 2B-i exactly): `theme`, `suppress_in_vscode`, `reduce_motion`, `text_scale`, `sound_enabled`, `sound_only_when_away`, `launch_at_login`. `launch_at_login` is set via the dedicated `set_launch_at_login` command (NOT `set_setting`). Pause is runtime via `set_paused`.
- `get_settings` returns camelCase keys: `theme, suppressInVscode, reduceMotion, textScale, soundEnabled, soundOnlyWhenAway, launchAtLogin, paused`.
- Theme values: `default`, `glass`, `brutal`, `terminal`, `panel`. Text scale range: 0.9–1.4 step 0.05.
- Changing the theme in the panel must re-skin the panel itself live (set `document.documentElement.dataset.theme`) — the alert window already updates via the `ma://settings` event 2B-i emits.
- The panel must reuse the existing `theme.css`/`settings.css` look; controls are styled in `settings.css`.
- Keep all existing tests green (44 Rust + 32 frontend) and `tsc` clean. Commit after each task.

## File structure
- `app/src/settings-ui.ts` — rebuilt `buildPanel()` with drawers + controls (pure, tested).
- `app/src/settings.css` — control styles (toggle/slider/swatches/expanded drawer).
- `app/src/settings.ts` — load + bind (event delegation → commands).
- `app/src/sound.ts` — **new** `playChime()` (Web Audio).
- `app/src/main.ts` — play the chime on show when `playSound`.
- `app/src-tauri/src/presenter.rs` — compute `playSound` into the payload.
- `app/src-tauri/src/settings_window.rs` — pure `should_play_sound(...)` helper (tested).
- Tests: `app/src/settings-ui.test.ts`, `app/src-tauri/src/settings_window.rs` (inline).

---

## Task 1: Rebuild the panel with drawers + controls (pure builder)

**Files:** Modify `app/src/settings-ui.ts`; Test `app/src/settings-ui.test.ts`.

**Interfaces:** `buildPanel()` returns the panel with: command center (`.sp-master[data-action="pause"]` master toggle + tiles `.sp-tile[data-action]` for `test`/`mute`/`quit`); four drawers whose bodies (`.sp-drawer-body`) contain the controls below, each control carrying `data-setting` + `data-type` (or `data-action`):
- **Appearance:** theme swatches `.sp-swatches[data-setting="theme"]` (a `.sp-swatch[data-value=...]` per theme), text-size `input.sp-slider[data-setting="text_scale"]`, reduce-motion `.sp-toggle[data-setting="reduce_motion"]`.
- **Attention:** sound `.sp-toggle[data-setting="sound_enabled"]`, only-when-away `.sp-toggle[data-setting="sound_only_when_away"]`.
- **General:** launch-at-login `.sp-toggle[data-setting="launch_at_login"]`.
- **Safety:** hide-in-vscode `.sp-toggle[data-setting="suppress_in_vscode"]`, advanced-patterns `.sp-action[data-action="open_config"]`.

- [ ] **Step 1: Write the failing test** — replace the existing `buildPanel` test in `app/src/settings-ui.test.ts` with:

```ts
import { describe, it, expect } from "vitest";
import { buildPanel } from "./settings-ui";

describe("buildPanel", () => {
  it("renders the command center actions", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-master[data-action="pause"]')).toBeTruthy();
    for (const a of ["test", "mute", "quit"]) {
      expect(el.querySelector(`.sp-tile[data-action="${a}"]`)).toBeTruthy();
    }
  });
  it("renders every setting control with its data-setting key", () => {
    const el = buildPanel();
    for (const key of ["text_scale", "reduce_motion", "sound_enabled", "sound_only_when_away", "launch_at_login", "suppress_in_vscode"]) {
      expect(el.querySelector(`[data-setting="${key}"]`), key).toBeTruthy();
    }
    expect(el.querySelector('.sp-swatches[data-setting="theme"]')).toBeTruthy();
    expect(el.querySelectorAll('.sp-swatch').length).toBe(5);
    expect(el.querySelector('.sp-action[data-action="open_config"]')).toBeTruthy();
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — in `app/`: `npm test -- settings-ui`.

- [ ] **Step 3: Implement.** Replace `app/src/settings-ui.ts` with:

```ts
// Pure builder for the settings panel. Controls carry data-setting/data-type/data-action;
// settings.ts binds them generically. No behavior here.
const THEMES = ["default", "glass", "brutal", "terminal", "panel"];
const THEME_LABEL: Record<string, string> = {
  default: "Default", glass: "Glass", brutal: "Brutalist", terminal: "Terminal", panel: "Panel",
};

function toggle(setting: string): string {
  return `<button class="sp-toggle" role="switch" data-setting="${setting}" data-type="toggle"></button>`;
}
function row(label: string, control: string): string {
  return `<div class="sp-row"><span class="sp-row-label">${label}</span>${control}</div>`;
}

const DRAWERS: { name: string; body: string }[] = [
  { name: "Appearance", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Theme</span>` +
      `<div class="sp-swatches" data-setting="theme" data-type="swatches">` +
      THEMES.map((t) => `<button class="sp-swatch" data-value="${t}" title="${THEME_LABEL[t]}"><span class="sp-swatch-prev sp-prev-${t}"></span><span class="sp-swatch-name">${THEME_LABEL[t]}</span></button>`).join("") +
      `</div></div>` +
      row("Text size", `<input type="range" class="sp-slider" data-setting="text_scale" data-type="slider" min="0.9" max="1.4" step="0.05">`) +
      row("Reduce motion", toggle("reduce_motion")),
  },
  { name: "Attention", body:
      row("Sound on alert", toggle("sound_enabled")) +
      row("Only when I'm away", toggle("sound_only_when_away")),
  },
  { name: "General", body:
      row("Launch at login", toggle("launch_at_login")),
  },
  { name: "Safety & scope", body:
      row("Hide while in VS Code", toggle("suppress_in_vscode")) +
      row("Advanced patterns", `<button class="sp-action" data-action="open_config">Edit config…</button>`),
  },
];

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.innerHTML =
    `<div class="sp-tail"></div>` +
    `<div class="sp-head"><span class="sp-logo"></span><span class="sp-title">Mouse Alerts</span><span class="sp-status">Listening</span></div>` +
    `<div class="sp-cc">` +
      `<div class="sp-master" data-action="pause"><span class="sp-master-label">Alerts Active</span><span class="sp-master-tog"></span></div>` +
      `<div class="sp-tiles">` +
        `<div class="sp-tile" data-action="test">Test</div>` +
        `<div class="sp-tile" data-action="mute">Mute</div>` +
        `<div class="sp-tile" data-action="quit">Quit</div>` +
      `</div>` +
    `</div>` +
    DRAWERS.map((d) =>
      `<div class="sp-drawer"><div class="sp-drawer-head"><span class="sp-drawer-title">${d.name}</span><span class="sp-chevron">›</span></div>` +
      `<div class="sp-drawer-body">${d.body}</div></div>`
    ).join("");
  return panel;
}
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- settings-ui`, then full `npm test`.

- [ ] **Step 5: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts
git commit -m "feat(settings): panel controls — drawers, toggles, slider, theme swatches"
```

---

## Task 2: Style the controls (settings.css)

**Files:** Modify `app/src/settings.css`. (No new test; visual — verified manually.)

- [ ] **Step 1: Append control styles** to `app/src/settings.css`:

```css
/* drawer bodies collapse by default; .open reveals them */
.sp-drawer-body { max-height: 0; overflow: hidden; }
.sp-drawer.open .sp-drawer-body { max-height: 600px; padding: 2px 14px 10px; }
.sp-drawer.open .sp-chevron { transform: rotate(90deg); }
.sp-chevron { transition: transform .15s; }
.sp-row { display: flex; align-items: center; gap: 10px; padding: 9px 2px; }
.sp-row-label { font-size: 13px; flex: 1; }
.sp-row-col { flex-direction: column; align-items: stretch; gap: 8px; }
/* toggle */
.sp-toggle { flex: none; width: 38px; height: 22px; border: 0; border-radius: 13px; background: #3a3a4d; position: relative; cursor: pointer; }
.sp-toggle[aria-checked="true"] { background: #89b4fa; }
.sp-toggle::after { content: ""; position: absolute; top: 3px; left: 3px; width: 16px; height: 16px; border-radius: 50%; background: #fff; transition: left .12s; }
.sp-toggle[aria-checked="true"]::after { left: 19px; }
/* slider */
.sp-slider { flex: none; width: 120px; accent-color: #89b4fa; }
/* swatches */
.sp-swatches { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
.sp-swatch { border: 2px solid transparent; border-radius: 8px; background: none; padding: 0; cursor: pointer; overflow: hidden; }
.sp-swatch[aria-pressed="true"] { border-color: #89b4fa; }
.sp-swatch-prev { display: block; height: 26px; }
.sp-swatch-name { display: block; font-size: 9px; padding: 2px 0; background: #1d1d29; color: #cdd0e6; }
.sp-prev-default { background: #1e1e2e; border-bottom: 3px solid #fab387; }
.sp-prev-glass { background: linear-gradient(135deg,#3a4a78,#1a1c2a); border-bottom: 3px solid #94e2d5; }
.sp-prev-brutal { background: #111; border-bottom: 3px solid #fab387; }
.sp-prev-terminal { background: #0b0e0b; border-bottom: 3px solid #7CFC9E; }
.sp-prev-panel { background: linear-gradient(90deg,#fab387 30%,#1e1e2e 30%); }
/* action button + active states */
.sp-action { width: 100%; padding: 9px; border: 1px solid #2c2c3e; border-radius: 8px; background: #21212f; color: #cdd0e6; cursor: pointer; font-size: 12.5px; }
.sp-tile[data-on="false"] { opacity: .55; }
.sp-master[data-paused="true"] .sp-master-tog { background: #585b70; }
.sp-master[data-paused="true"] .sp-master-tog::after { left: 3px; }
.sp-master[data-paused="true"] .sp-master-label::after { content: " (paused)"; color: #f38ba8; font-weight: 400; font-size: 12px; }
```

- [ ] **Step 2: Build check** — `npx tsc --noEmit` (no TS change) and `npm test` (still green).

- [ ] **Step 3: Commit**

```bash
git add app/src/settings.css
git commit -m "style(settings): control styles — toggles, slider, theme swatches, drawers"
```

---

## Task 3: Wire the panel to the commands (settings.ts)

**Files:** Modify `app/src/settings.ts`. (Behavior is Tauri-IPC; verified manually.)

**Interfaces:** Consumes `get_settings`/`set_setting`/`set_launch_at_login`/`set_paused`/`trigger_test`/`quit_app`/`open_config`.

- [ ] **Step 1: Implement.** Replace `app/src/settings.ts` with:

```ts
import "./theme.css";
import "./settings.css";
import { buildPanel } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
};

const panel = buildPanel();
document.getElementById("panel-root")!.replaceChildren(panel);

function reflect(s: Settings) {
  document.documentElement.dataset.theme = s.theme || "default";
  panel.querySelectorAll<HTMLButtonElement>(".sp-toggle").forEach((t) => {
    const key = t.dataset.setting!;
    t.setAttribute("aria-checked", String(!!s[CAMEL[key]]));
  });
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="text_scale"]');
  if (slider) slider.value = String(s.textScale ?? 1);
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  const mute = panel.querySelector<HTMLElement>('.sp-tile[data-action="mute"]');
  if (mute) mute.dataset.on = String(s.soundEnabled);
  const master = panel.querySelector<HTMLElement>(".sp-master");
  if (master) master.dataset.paused = String(s.paused);
}

invoke<Settings>("get_settings").then(reflect).catch(() => {
  document.documentElement.dataset.theme = "default";
});

async function setSetting(key: string, value: unknown) {
  if (key === "launch_at_login") await invoke("set_launch_at_login", { on: value });
  else await invoke("set_setting", { key, value });
}

// One delegated click handler for the whole panel.
panel.addEventListener("click", async (e) => {
  const el = e.target as HTMLElement;
  const head = el.closest(".sp-drawer-head");
  if (head) { head.parentElement!.classList.toggle("open"); return; }

  const toggle = el.closest<HTMLButtonElement>(".sp-toggle");
  if (toggle) {
    const on = toggle.getAttribute("aria-checked") !== "true";
    toggle.setAttribute("aria-checked", String(on));
    await setSetting(toggle.dataset.setting!, on);
    return;
  }

  const swatch = el.closest<HTMLButtonElement>(".sp-swatch");
  if (swatch) {
    panel.querySelectorAll(".sp-swatch").forEach((s) => s.setAttribute("aria-pressed", "false"));
    swatch.setAttribute("aria-pressed", "true");
    const theme = swatch.dataset.value!;
    document.documentElement.dataset.theme = theme; // re-skin the panel live
    await setSetting("theme", theme);
    return;
  }

  const action = el.closest<HTMLElement>("[data-action]")?.dataset.action;
  if (action === "pause") {
    const master = panel.querySelector<HTMLElement>(".sp-master")!;
    const paused = master.dataset.paused !== "true";
    master.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  } else if (action === "test") { await invoke("trigger_test"); }
  else if (action === "quit") { await invoke("quit_app"); }
  else if (action === "mute") {
    const tile = el.closest<HTMLElement>('.sp-tile[data-action="mute"]')!;
    const on = tile.dataset.on !== "true"; // toggling sound_enabled
    tile.dataset.on = String(on);
    await setSetting("sound_enabled", on);
    const t = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="sound_enabled"]');
    if (t) t.setAttribute("aria-checked", String(on));
  } else if (action === "open_config") { await invoke("open_config"); }
});

// Slider is an input event, not click.
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting("text_scale", Number(slider.value));
});
```

- [ ] **Step 2: Typecheck + tests** — `npx tsc --noEmit`; `npm test` (existing tests still green).

- [ ] **Step 3: Manual verify** — `npm run tauri dev`; open the panel; expand drawers; flip toggles and watch `config.toml` update; drag the text-size slider and fire a Test alert (it resizes); click a theme swatch (panel re-skins + alerts adopt it); Test tile pops an alert; master toggle pauses (a real hook then defers); Quit exits.

- [ ] **Step 4: Commit**

```bash
git add app/src/settings.ts
git commit -m "feat(settings): wire panel controls to the settings commands"
```

---

## Task 4: Sound on alert (chime)

**Files:** Create `app/src/sound.ts`; modify `app/src/main.ts`, `app/src-tauri/src/presenter.rs`, `app/src-tauri/src/settings_window.rs`. Test inline in `settings_window.rs`.

**Interfaces:** `should_play_sound(sound_enabled: bool, only_when_away: bool, at_terminal: bool) -> bool` (play when enabled AND (not only-when-away OR not at the project's terminal)). The presenter adds `"playSound"` (bool) to the payload; the box plays a chime when it's true.

- [ ] **Step 1: Write the failing Rust test** — add to `settings_window.rs` tests:

```rust
#[test]
fn sound_gating() {
    assert!(!should_play_sound(false, false, false)); // disabled
    assert!(should_play_sound(true, false, true));     // enabled, not away-gated
    assert!(!should_play_sound(true, true, true));     // away-only, but at terminal
    assert!(should_play_sound(true, true, false));     // away-only, and away
}
```

- [ ] **Step 2: Run — expect FAIL** — `cargo test -p app sound_gating`.

- [ ] **Step 3: Implement the helper** in `settings_window.rs`:

```rust
/// Whether to play the alert chime. `at_terminal` = the user is focused on this project's
/// VS Code/terminal (so they already see the request and don't need a sound).
pub fn should_play_sound(sound_enabled: bool, only_when_away: bool, at_terminal: bool) -> bool {
    sound_enabled && (!only_when_away || !at_terminal)
}
```

- [ ] **Step 4: Presenter computes `playSound`.** In `app/src-tauri/src/presenter.rs`, read `sound_enabled` + `sound_only_when_away` in the same locked block as the other settings. Before building the payload, compute:

```rust
            let at_terminal = foreground::is_matching_vscode(
                foreground::current_foreground().as_ref(), &req.project);
            let play_sound = crate::settings_window::should_play_sound(
                sound_enabled, sound_only_when_away, at_terminal);
```

Add `"playSound": play_sound,` to the `json!` payload. (`foreground` is already a dependency used by `watch_for_dismiss`.)

- [ ] **Step 5: The chime.** Create `app/src/sound.ts`:

```ts
// A short two-note chime via Web Audio (no asset). Best-effort; ignores any audio errors.
export function playChime(): void {
  try {
    const Ctx = window.AudioContext || (window as any).webkitAudioContext;
    const ctx = new Ctx();
    const now = ctx.currentTime;
    const notes = [880, 1174.66]; // A5, D6
    notes.forEach((f, i) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = f;
      const t = now + i * 0.12;
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(0.18, t + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.28);
      osc.connect(gain).connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.3);
    });
    setTimeout(() => ctx.close(), 800);
  } catch { /* no audio available — ignore */ }
}
```

- [ ] **Step 6: Play it on show.** In `app/src/main.ts`: add `import { playChime } from "./sound";` and, inside the `ma://show` handler (after `applySettings(...)`), add: `if ((e.payload as Payload & { playSound?: boolean }).playSound) playChime();`. (Add `playSound?: boolean` to the `Payload` type in `render.ts`.)

- [ ] **Step 7: Tests + build** — `cargo test` (incl. `sound_gating`) + `cargo build -p app`; `npm test` + `npx tsc --noEmit`. All PASS.

- [ ] **Step 8: Commit**

```bash
git add app/src/sound.ts app/src/main.ts app/src/render.ts app/src-tauri/src/presenter.rs app/src-tauri/src/settings_window.rs
git commit -m "feat(settings): chime on alert (sound_enabled + only-when-away gating)"
```

---

## Manual verification (after all tasks)
- [ ] Open the panel; each drawer expands/collapses; every control reflects the persisted value on open.
- [ ] Toggle **Reduce motion** → fire a Test alert → no pulse/spin. Drag **Text size** → alert text scales. Toggle **Hide while in VS Code**, **Launch at login** (confirm autostart actually toggles), **Sound on alert**.
- [ ] Click each **theme swatch** → the panel re-skins immediately and the next alert adopts the theme.
- [ ] Command center: **master** pauses (a real hook defers, no box) and un-pauses; **Test** pops an alert; **Mute** flips sound + the Attention "Sound on alert" toggle stays in sync; **Quit** exits.
- [ ] **Advanced patterns** opens `config.toml`. Sound: with sound on, an alert chimes; with "only when I'm away" on while focused in the project's VS Code, it stays silent.

## Self-review notes (done during planning)
- **Spec coverage:** §5.2 expandable drawers + command center → Tasks 1–3; §5.3 v1 controls (theme picker, text size, reduce motion, sound + only-when-away, launch at login, hide-in-vscode, advanced patterns, test, quit, pause) → Tasks 1/3; sound-on-alert → Task 4. The text-scale + reduce-motion + theme **live-apply** path was built in 2B-i; this plan only drives it.
- **Type/name consistency:** control `data-setting` keys are the snake_case command keys; `CAMEL` maps them to the camelCase `get_settings` shape. `launch_at_login` routed to `set_launch_at_login` (the 2B-i foot-gun guard). `should_play_sound` defined in `settings_window.rs`, used by the presenter; `playSound` payload key read in `main.ts`.
- **Known caveat:** `playChime` may be blocked by the browser autoplay policy until the page has had a user gesture; in a Tauri webview this is generally permitted, but if silent, a one-time gesture or an `autoplayPolicy` webview arg may be needed (flag at manual verification).
- **Out of scope:** the deferred settings from §8 (timed pause, alert history, etc.) remain deferred.
```
