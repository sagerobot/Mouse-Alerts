# Sound Settings Reorg Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the alert **Volume** control to the always-visible command center and gather the tone controls (chime, preview, only-when-away) into a dedicated, discoverable **"Sound"** drawer.

**Architecture:** Frontend-only reorg of the settings panel. `settings-ui.ts` is a pure DOM builder (unit-tested with Vitest); `settings.ts` binds controls generically and applies enable/disable "locks." We add one new lock (`setSoundLock`) and relocate existing controls. No protocol, Rust, or config changes — every key already exists and is wired.

**Tech Stack:** TypeScript, Vitest (jsdom), vanilla DOM, CSS. Tauri v2 app.

## Global Constraints

- **No backend changes.** `sound_enabled`, `sound_volume`, `sound_chime`, `sound_only_when_away` already exist in `classify::Config`, `apply_setting`, `get_settings`, and the `ma://show` payload. Do not touch any `.rs` file.
- **Commit convention (CLAUDE.md):** *Branch for changes; commit/push only when asked.* Before Task 1, create a branch `feat/sound-settings-reorg`. The commit steps below stage + commit locally on that branch; do **not** push.
- **Windows / PowerShell shell.** Run frontend commands from the `app/` directory.
- **`settings.ts` is not unit-tested** (it imports `@tauri-apps/api` at module load). Its wiring is verified by `npx tsc --noEmit`, the Vitest regression suite, and manual check — not a new unit test.
- The `▶` glyph and existing button/label copy are reused verbatim from the current panel.

---

### Task 1: Relocate sound controls + add `setSoundLock` (`settings-ui.ts`)

Move Volume into the command center, create the "Sound" drawer, strip sound items from "Attention", and add a lock that greys the volume slider when Sound is off. All in the pure DOM builder, fully unit-tested.

**Files:**
- Modify: `app/src/settings-ui.ts` (the `DRAWERS` array + `buildPanel()` command-center block; add `setSoundLock`)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: existing helpers `toggle(setting)`, `row(label, control, tip)`, `info(text)`, `TIPS` (already has `volume`, `chime`, `onlyAway`, `suppressBg`).
- Produces: `export function setSoundLock(panel: HTMLElement, disabled: boolean): void` — mirrors `setGameModeLock`/`setSpotifyLock`. Toggles the `disabled` attribute on the `sound_volume` slider and the `sp-row-disabled` class on its container. `settings.ts` (Task 2) imports it.

- [ ] **Step 1: Write the failing tests**

Add to `app/src/settings-ui.test.ts`. First update the import line at the top:

```ts
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";
```

Then append this describe block:

```ts
describe("sound settings placement", () => {
  const drawerByTitle = (panel: HTMLElement, title: string) =>
    [...panel.querySelectorAll<HTMLElement>(".sp-drawer")].find(
      (d) => d.querySelector(".sp-drawer-title")?.textContent === title);

  it("puts the volume slider in the command center", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-cc .sp-slider[data-setting="sound_volume"]')).not.toBeNull();
  });

  it("has a Sound drawer with chime select, preview, and only-when-away", () => {
    const panel = buildPanel();
    const drawer = drawerByTitle(panel, "Sound");
    expect(drawer).toBeTruthy();
    expect(drawer!.querySelector('.sp-select[data-setting="sound_chime"]')).not.toBeNull();
    expect(drawer!.querySelector('[data-action="preview_chime"]')).not.toBeNull();
    expect(drawer!.querySelector('.sp-toggle[data-setting="sound_only_when_away"]')).not.toBeNull();
  });

  it("removes sound controls from Attention but keeps bg suppression", () => {
    const panel = buildPanel();
    const attention = drawerByTitle(panel, "Attention");
    expect(attention).toBeTruthy();
    expect(attention!.querySelector('[data-setting="sound_volume"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="sound_chime"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="sound_only_when_away"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="suppress_on_background_tasks"]')).not.toBeNull();
  });

  it("setSoundLock disables and re-enables the volume slider", () => {
    const panel = buildPanel();
    const sel = '.sp-slider[data-setting="sound_volume"]';
    setSoundLock(panel, true);
    const slider = panel.querySelector<HTMLElement>(sel)!;
    expect(slider.hasAttribute("disabled")).toBe(true);
    expect(slider.closest(".sp-master")!.classList.contains("sp-row-disabled")).toBe(true);
    setSoundLock(panel, false);
    expect(panel.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
    expect(slider.closest(".sp-master")!.classList.contains("sp-row-disabled")).toBe(false);
  });
});
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL — `setSoundLock` is not exported (import error) and/or the placement assertions fail (volume not in `.sp-cc`, no "Sound" drawer).

- [ ] **Step 3: Add the Volume row to the command center**

In `app/src/settings-ui.ts`, inside `buildPanel()`, find the `.sp-cc` block. Insert a Volume row **between** the `Sound` toggle row and the `Hide in VS Code` row:

```ts
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Sound${info(TIPS.sound)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="sound_enabled" data-type="toggle"></button></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Volume${info(TIPS.volume)}</span>` +
        `<input type="range" class="sp-slider" data-setting="sound_volume" data-type="slider" min="0" max="1" step="0.05"></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Hide in VS Code${info(TIPS.vscode)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="suppress_in_vscode" data-type="toggle"></button></div>` +
```

(The `<div class="sp-master ...">Volume...</div>` line is the only addition; the Sound and Hide-in-VS-Code lines are shown unchanged for placement.)

- [ ] **Step 4: Add the "Sound" drawer and strip the "Attention" drawer**

In the `DRAWERS` array, insert a new "Sound" entry **immediately after** the `Appearance` entry (before `Attention`):

```ts
  { name: "Sound", body:
      `<div class="sp-row"><span class="sp-row-label">Chime${info(TIPS.chime)}</span>` +
      `<select class="sp-select" data-setting="sound_chime" data-type="select">` +
      `<option value="chime">Chime</option><option value="soft">Soft</option><option value="ping">Ping</option><option value="marimba">Marimba</option>` +
      `</select></div>` +
      `<button class="sp-action" data-action="preview_chime">▶ Preview chime</button>` +
      row("Only play when I'm away", toggle("sound_only_when_away"), TIPS.onlyAway),
  },
```

Then replace the entire existing `Attention` entry with this reduced version (only the background-task toggle remains):

```ts
  { name: "Attention", body:
      row("Silence during background tasks", toggle("suppress_on_background_tasks"), TIPS.suppressBg),
  },
```

- [ ] **Step 5: Add the `setSoundLock` helper**

In `app/src/settings-ui.ts`, next to `setGameModeLock` / `setSpotifyLock`, add:

```ts
// The volume slider only matters while Sound is on; grey it out (and block interaction)
// otherwise. The slider lives in the command center (a .sp-master row), not a .sp-row, so we
// dim whichever container holds it. Pure DOM so it is unit-testable.
export function setSoundLock(panel: HTMLElement, disabled: boolean): void {
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (slider) slider.toggleAttribute("disabled", disabled);
  const container = slider?.closest<HTMLElement>(".sp-master, .sp-row");
  if (container) container.classList.toggle("sp-row-disabled", disabled);
}
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: PASS — the new `sound settings placement` block passes, and the pre-existing tests (`alert sound controls`, `background-task suppression`, command-center checks) still pass (the sound controls are location-agnostic in those, and `suppress_on_background_tasks` still exists).

- [ ] **Step 7: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts
git commit -m "feat(sound): move volume to command center, add Sound drawer + setSoundLock"
```

---

### Task 2: Wire `setSoundLock` in `settings.ts` + CSS polish

Apply the lock on load and when the Sound master toggle flips, and make sure the command-center slider row reads well and dims when disabled.

**Files:**
- Modify: `app/src/settings.ts` (import; `reflect()`; the `.sp-toggle` click handler)
- Modify: `app/src/settings.css` (disabled slider affordance)

**Interfaces:**
- Consumes: `setSoundLock(panel, disabled)` from Task 1; existing `Settings.soundEnabled` and the `reflect(s)` / click-handler structure.
- Produces: nothing new for later tasks (final task).

- [ ] **Step 1: Import `setSoundLock`**

In `app/src/settings.ts`, update the import from `./settings-ui`:

```ts
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";
```

- [ ] **Step 2: Apply the lock on load in `reflect()`**

In `reflect(s)`, next to the existing `setGameModeLock` / `setSpotifyLock` calls, add:

```ts
  setSoundLock(panel, !s.soundEnabled);
```

- [ ] **Step 3: Apply the lock when the Sound toggle flips**

In the `.sp-toggle` click handler (where `game_mode` is special-cased after `await setSetting(...)`), add a sibling case:

```ts
    if (toggle.dataset.setting === "sound_enabled") setSoundLock(panel, !on);
```

- [ ] **Step 4: CSS — block interaction on the disabled slider**

In `app/src/settings.css`, next to the existing `.sp-row-disabled .sp-toggle { pointer-events: none; }` rule, add a sibling so a dimmed volume slider is also inert (belt-and-suspenders with the native `disabled` attribute):

```css
.sp-row-disabled .sp-slider { pointer-events: none; }
```

- [ ] **Step 5: Typecheck and run the full frontend suite**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: PASS — no type errors; all Vitest suites green (Task 1's new tests + existing).

- [ ] **Step 6: Manual verification (tauri dev)**

Per CLAUDE.md, the panel change only shows after a real build, but layout/behavior can be checked in dev. Run: `cd app && npx tauri dev`. Confirm:
  1. **Volume** appears at the top (command center) directly under the **Sound** toggle.
  2. Turning **Sound** off greys out the Volume slider and blocks dragging; turning it back on restores it.
  3. A **Sound** drawer exists with the Chime selector, **▶ Preview chime** (plays the selected chime at the current volume), and **Only play when I'm away**.
  4. The **Attention** drawer now shows only **Silence during background tasks**.

- [ ] **Step 7: Commit**

```bash
git add app/src/settings.ts app/src/settings.css
git commit -m "feat(sound): wire setSoundLock on load + toggle, dim disabled slider"
```

---

## Post-implementation: rebuild the daemon (when asked)

The everyday daemon runs from `target/release/app.exe`. To see the reorg in the real tray panel (not just dev), per CLAUDE.md: stop the running daemon, rebuild with the Tauri CLI, relaunch. Do this only when the user asks.

```powershell
Get-Process app | Stop-Process -Force
cd app; npx tauri build --no-bundle
Start-Process "..\target\release\app.exe"
```

---

## Self-Review

**Spec coverage:**
- Volume → command center under Sound toggle → Task 1 Step 3. ✓
- Volume greyed when Sound off (new `setSoundLock`) → Task 1 Step 5 + Task 2 Steps 2–4. ✓
- New "Sound" drawer (chime + preview + only-when-away) → Task 1 Step 4. ✓
- "Only play when I'm away" relocated (the existing "no tone in VS Code" behavior) → Task 1 Step 4. ✓
- Attention drawer keeps only "Silence during background tasks" → Task 1 Step 4. ✓
- No backend changes → Global Constraints; no `.rs` files touched. ✓
- Preview keeps working from its new drawer location (reads volume via `[data-setting="sound_volume"]`) → unchanged handler, noted in spec §3; regression-covered by Task 2 Step 5. ✓
- Tests: command-center slider, Sound drawer contents, Attention stripped, `setSoundLock` → Task 1 Step 1. ✓

**Placeholder scan:** No TBD/TODO; every code step shows complete code. ✓

**Type consistency:** `setSoundLock(panel: HTMLElement, disabled: boolean)` is defined identically in Task 1 (Interfaces + Step 5) and consumed in Task 2 (import + two call sites). Selector `.sp-slider[data-setting="sound_volume"]` is used consistently. ✓
