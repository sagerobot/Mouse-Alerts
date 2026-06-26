# Standardized Buttons + Attention-Grabbing Box Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give every alert button a consistent, legible style and make the box grab attention with an energetic entrance plus a continuous rotating edge gradient (state-colored).

**Architecture:** This is a near-pure frontend change. All styling lives in `app/src/theme.css`; the only logic change is in `app/src/main.ts`, which must size the window to include a new transparent "stage" margin so shadow/glow/overshoot are not clipped. The box DOM (`app/src/render.ts`) is **not** changed — the danger state already applies the `ma-danger` class, and the OK button already has the `ma-btn-ask` class that today simply lacks a CSS rule.

**Tech Stack:** TypeScript, Vite, Tauri 2 (WebView2 / Chromium), Vitest + happy-dom for unit tests. Plain CSS (modern features: `@property`, animated `conic-gradient`, `prefers-reduced-motion` — all supported by WebView2).

## Global Constraints

- All new colors MUST be expressed as `--ma-*` CSS custom properties (Themes/Peacock will override them).
- Preserve `main.ts`'s cold-window sizing approach: synchronous `getBoundingClientRect` measurement, NO `requestAnimationFrame` (it does not fire on a cold/hidden WebView2 window).
- Preserve all decision semantics (`allow`/`deny`/`ask`) and the dangerous-action 1s Approve hold in `render.ts`.
- Provide a `prefers-reduced-motion: reduce` fallback: no entrance overshoot (plain fade-in), no rotation (static gradient border).
- The dangerous box's animated border REPLACES the current static `outline: 2px solid var(--ma-danger)`.
- The transparent stage margin constant MUST be kept in sync between `app/src/layout.ts` (TS) and the `body` padding in `app/src/theme.css` (CSS cannot import the TS constant).
- The box window's initial width in `tauri.conf.json` MUST equal `BOX_WIDTH + 2*STAGE` so the synchronous height measurement happens at the true content width (otherwise the measured box wraps narrower and reports a too-tall height).

---

## File Structure

- `app/src/theme.css` (modify) — all button, entrance, gradient, glow, reduced-motion styling + the `body` stage padding.
- `app/src/layout.ts` (create) — pure constants/helper for window sizing including the stage margin. Single responsibility: turn a measured box height into a window size.
- `app/src/main.ts` (modify) — use the `layout.ts` helper when calling `setSize`.
- `app/src-tauri/tauri.conf.json` (modify) — bump the `box` window initial width to match `BOX_WIDTH + 2*STAGE`.
- `app/src/layout.test.ts` (create) — unit test for the sizing helper.
- `app/src/theme.test.ts` (create) — text-based regression guards for the specific CSS contracts that broke or are critical (missing button rule; danger outline replacement).
- `app/src/render.test.ts` (unchanged) — existing structural tests; must stay green throughout (regression guard).

**Note on testing CSS:** happy-dom does not compute styles from a stylesheet, so colors/animations cannot be asserted via `getComputedStyle`. Behavioral unit tests cover the sizing math (`layout.test.ts`); targeted text assertions on `theme.css` guard the exact regressions this plan fixes (`theme.test.ts`). Visual aspects (the pop, the rotating gradient, colors) are verified by running the app and triggering real alerts — see each task's manual-verification step.

---

### Task 1: Standardize button styles

**Files:**
- Modify: `app/src/theme.css`
- Test: `app/src/theme.test.ts` (create)

**Interfaces:**
- Consumes: nothing.
- Produces: CSS classes `.ma-btn-allow` (affirmative), `.ma-btn-deny` + `.ma-btn-ask` (shared neutral), with `:hover`/`:active` feedback. Vars `--ma-neutral-bg`, `--ma-neutral-fg`. Task 4 (and the future pause-video ▶ button) reuse `.ma-btn` / `.ma-btn-ask`.

- [ ] **Step 1: Write the failing test**

Create `app/src/theme.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const css = readFileSync(fileURLToPath(new URL("./theme.css", import.meta.url)), "utf8");

describe("theme.css button contract", () => {
  it("defines the neutral fill vars", () => {
    expect(css).toMatch(/--ma-neutral-bg\s*:/);
    expect(css).toMatch(/--ma-neutral-fg\s*:/);
  });

  it("gives the OK/ask button a real fill (the bug was a missing .ma-btn-ask rule)", () => {
    // A rule whose selector list includes .ma-btn-ask and sets a background.
    const askRule = css.match(/\.ma-btn-ask[^{]*\{[^}]*\}/);
    expect(askRule, ".ma-btn-ask rule must exist").not.toBeNull();
    expect(askRule![0]).toMatch(/background/);
  });

  it("gives buttons hover feedback", () => {
    expect(css).toMatch(/\.ma-btn:hover/);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npm test -- theme.test.ts`
Expected: FAIL — the `.ma-btn-ask` rule and neutral vars do not exist yet.

- [ ] **Step 3: Implement the button styles**

In `app/src/theme.css`, add the neutral vars to `:root` (after the `--ma-approve-fg` line):

```css
  --ma-neutral-bg: #585b70; --ma-neutral-fg: #e6e6f0;
```

Change the existing `--ma-deny-bg` declaration in `:root` to alias the neutral var:

```css
  --ma-approve-bg: var(--ma-accent); --ma-deny-bg: var(--ma-neutral-bg);
```

Replace the button rules block:

```css
.ma-btn-allow { background: var(--ma-approve-bg); color: var(--ma-approve-fg); }
.ma-btn-deny { background: var(--ma-deny-bg); }
.ma-btn:disabled { opacity: .4; cursor: default; }
```

with:

```css
.ma-btn-allow { background: var(--ma-approve-bg); color: var(--ma-approve-fg); }
.ma-btn-deny, .ma-btn-ask { background: var(--ma-neutral-bg); color: var(--ma-neutral-fg); }
.ma-btn:hover:not(:disabled) { filter: brightness(1.12); }
.ma-btn:active:not(:disabled) { transform: translateY(1px); }
.ma-btn:disabled { opacity: .4; cursor: default; filter: none; transform: none; }
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npm test`
Expected: PASS — `theme.test.ts` green AND all existing `render.test.ts` tests still green.

- [ ] **Step 5: Manual verification**

Run: `cd app && npm run tauri dev`
Trigger a "Claude is waiting" notification (let a Claude turn end in a watched project) and a question alert. Observe: the **OK** button is now a solid neutral pill identical to **Deny**, clearly legible (no transparent/fill-less look), and brightens on hover / presses down on active. Approve still reads as the accent button.

- [ ] **Step 6: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "fix: standardize button styling, give OK/ask button a real fill"
```

---

### Task 2: Stage margin + window-sizing helper

**Files:**
- Create: `app/src/layout.ts`
- Create: `app/src/layout.test.ts`
- Modify: `app/src/main.ts`
- Modify: `app/src/theme.css`
- Modify: `app/src-tauri/tauri.conf.json`

**Interfaces:**
- Consumes: nothing.
- Produces: `export const STAGE: number`, `export const BOX_WIDTH: number`, and `export function windowSizeForBox(boxHeight: number): { width: number; height: number }`. `main.ts` consumes `windowSizeForBox`. Tasks 3 & 4 rely on the resulting transparent margin so their shadow/glow/overshoot render unclipped.

- [ ] **Step 1: Write the failing test**

Create `app/src/layout.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { STAGE, BOX_WIDTH, windowSizeForBox } from "./layout";

describe("windowSizeForBox", () => {
  it("adds the stage margin on all four sides", () => {
    expect(windowSizeForBox(100)).toEqual({
      width: BOX_WIDTH + 2 * STAGE,
      height: 100 + 2 * STAGE,
    });
  });

  it("rounds a fractional measured height up before adding the margin", () => {
    expect(windowSizeForBox(100.2).height).toBe(101 + 2 * STAGE);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npm test -- layout.test.ts`
Expected: FAIL — `./layout` does not exist.

- [ ] **Step 3: Implement the helper**

Create `app/src/layout.ts`:

```ts
/**
 * Transparent margin (px) around the box inside the window, so the drop shadow,
 * rotating-gradient glow, and entrance-overshoot frames are not clipped by the OS
 * window edge. MUST stay in sync with the `body` padding in theme.css and with the
 * box window's initial width in tauri.conf.json (width = BOX_WIDTH + 2*STAGE).
 */
export const STAGE = 16;

/** Fixed box content width (px). The box fills the window minus the stage padding. */
export const BOX_WIDTH = 340;

/** Window size (incl. the stage margin) for a box of the given measured content height. */
export function windowSizeForBox(boxHeight: number): { width: number; height: number } {
  return {
    width: BOX_WIDTH + 2 * STAGE,
    height: Math.ceil(boxHeight) + 2 * STAGE,
  };
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cd app && npm test -- layout.test.ts`
Expected: PASS.

- [ ] **Step 5: Wire the helper into `main.ts`**

In `app/src/main.ts`, add to the imports at the top:

```ts
import { windowSizeForBox } from "./layout";
```

Replace these lines:

```ts
  const h = Math.ceil(box.getBoundingClientRect().height);
  await getCurrentWindow().setSize(new LogicalSize(340, h));
```

with:

```ts
  const { width, height } = windowSizeForBox(box.getBoundingClientRect().height);
  await getCurrentWindow().setSize(new LogicalSize(width, height));
```

- [ ] **Step 6: Add the stage padding to `theme.css`**

In `app/src/theme.css`, replace the `html, body` line:

```css
html, body { margin: 0; background: transparent; overflow: hidden; font-family: var(--ma-font); }
```

with:

```css
html, body { margin: 0; background: transparent; overflow: hidden; font-family: var(--ma-font); }
/* Stage margin: keep the 16px in sync with STAGE in layout.ts and the box width in tauri.conf.json. */
body { padding: 16px; box-sizing: border-box; }
```

- [ ] **Step 7: Bump the box window's initial width**

In `app/src-tauri/tauri.conf.json`, in the `box` window object, change:

```json
        "width": 340,
```

to:

```json
        "width": 372,
```

(372 = BOX_WIDTH 340 + 2 × STAGE 16. This keeps the measurement-time content width at 340 so the synchronous height read is accurate.)

- [ ] **Step 8: Run the unit tests**

Run: `cd app && npm test`
Expected: PASS — all tests green (sizing + existing render + theme).

- [ ] **Step 9: Manual verification**

Because `tauri.conf.json` changed, do a full rebuild per project convention (see memory: rebuild via tauri, not bare cargo):
Run: `cd app && npm run tauri build` then launch the built app (or `npm run tauri dev`).
Trigger an alert. Observe: the box now has even breathing room on all sides, the existing drop shadow is fully visible (previously clipped), and the box content width is unchanged (text wraps exactly as before — no taller/narrower box). Confirm the box is still positioned correctly at the cursor.

- [ ] **Step 10: Commit**

```bash
git add app/src/layout.ts app/src/layout.test.ts app/src/main.ts app/src/theme.css app/src-tauri/tauri.conf.json
git commit -m "feat: add transparent stage margin so shadow/glow/overshoot aren't clipped"
```

---

### Task 3: Entrance "pop" animation

**Files:**
- Modify: `app/src/theme.css`
- Test: `app/src/theme.test.ts` (extend)

**Interfaces:**
- Consumes: the stage margin from Task 2 (so the `1.04` overshoot frame is not clipped).
- Produces: a `@keyframes ma-pop` entrance animation on `.ma-box`, with a `prefers-reduced-motion` fade-in fallback.

- [ ] **Step 1: Write the failing test**

Append to `app/src/theme.test.ts`:

```ts
describe("theme.css entrance animation", () => {
  it("defines the pop keyframes and applies them to the box", () => {
    expect(css).toMatch(/@keyframes\s+ma-pop/);
    expect(css).toMatch(/\.ma-box[^{]*\{[^}]*animation[^}]*ma-pop/);
  });

  it("disables the overshoot under reduced motion", () => {
    expect(css).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npm test -- theme.test.ts`
Expected: FAIL — no `ma-pop` keyframes yet.

- [ ] **Step 3: Implement the entrance animation**

In `app/src/theme.css`, update the `.ma-box` rule to add the animation (keep all existing properties; add the two new lines):

```css
.ma-box {
  position: relative;
  background: var(--ma-bg); color: var(--ma-fg); border-radius: var(--ma-radius);
  padding: 12px 14px; box-shadow: 0 6px 24px rgba(0,0,0,.45); user-select: none;
  transform-origin: center;
  animation: ma-pop 320ms cubic-bezier(.22,1.2,.36,1) both;
}
```

Add the keyframes anywhere after the `.ma-box` rule:

```css
@keyframes ma-pop {
  0%   { opacity: 0; transform: scale(.85) translateY(8px); }
  70%  { opacity: 1; transform: scale(1.04) translateY(0); }
  100% { opacity: 1; transform: scale(1) translateY(0); }
}
```

Add a reduced-motion fallback at the end of the file (plain fade-in, no overshoot):

```css
@media (prefers-reduced-motion: reduce) {
  .ma-box { animation: ma-fade 160ms ease-out both; }
  @keyframes ma-fade { from { opacity: 0; } to { opacity: 1; } }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npm test`
Expected: PASS — `theme.test.ts` green and existing tests still green.

- [ ] **Step 5: Manual verification**

Run: `cd app && npm run tauri dev`
Trigger an alert. Observe: the box pops in with a quick scale-up + slight overshoot and upward settle (~0.3s), and the overshoot frame is NOT clipped at the edges (thanks to Task 2's margin). If you enable Windows "Show animations" off / reduced motion (Settings → Accessibility → Visual effects → Animation effects off), the box instead just fades in with no overshoot.

- [ ] **Step 6: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat: energetic pop-in entrance for the alert box (reduced-motion: fade)"
```

---

### Task 4: Rotating edge gradient + state color + glow

**Files:**
- Modify: `app/src/theme.css`
- Test: `app/src/theme.test.ts` (extend)

**Interfaces:**
- Consumes: the stage margin from Task 2 (so the outer glow is not clipped); the `ma-danger` class already applied by `render.ts`.
- Produces: an animated `conic-gradient` border on `.ma-box::before` driven by a registered `--ma-angle` property; calm accent for normal, faster/brighter red/orange for `.ma-danger`; the static danger `outline` is removed; reduced-motion gives a static gradient.

- [ ] **Step 1: Write the failing test**

Append to `app/src/theme.test.ts`:

```ts
describe("theme.css rotating edge gradient", () => {
  it("registers the angle property and animates a conic gradient", () => {
    expect(css).toMatch(/@property\s+--ma-angle/);
    expect(css).toMatch(/conic-gradient/);
    expect(css).toMatch(/@keyframes\s+ma-rotate/);
  });

  it("replaces the static danger outline with a state-colored treatment", () => {
    // The old static outline must be gone.
    expect(css).not.toMatch(/\.ma-box\.ma-danger\s*\{\s*outline:\s*2px solid var\(--ma-danger\)/);
    // Danger gradient/glow vars exist.
    expect(css).toMatch(/--ma-glow-danger\s*:/);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npm test -- theme.test.ts`
Expected: FAIL — no `@property --ma-angle` / `conic-gradient` yet, and the static outline still matches.

- [ ] **Step 3: Implement the rotating gradient**

In `app/src/theme.css`, add glow/border vars to `:root` (after the neutral vars from Task 1):

```css
  --ma-border-w: 2px;
  --ma-grad-1: var(--ma-accent); --ma-grad-2: #b4befe;
  --ma-grad-danger-1: var(--ma-danger); --ma-grad-danger-2: #fab387;
  --ma-glow: rgba(137,180,250,.45); --ma-glow-danger: rgba(243,139,168,.55);
  --ma-spin: 4s; --ma-spin-danger: 1.6s;
```

Register the animated angle property (add near the top, after `:root`):

```css
@property --ma-angle { syntax: "<angle>"; inherits: false; initial-value: 0deg; }
```

Add the rotating-border layer. The `::before` sits behind the box (`z-index: -1`), inset by the border width, painted with a rotating conic gradient, plus a soft drop-shadow glow:

```css
.ma-box::before {
  content: ""; position: absolute; z-index: -1;
  inset: calc(var(--ma-border-w) * -1);
  border-radius: calc(var(--ma-radius) + var(--ma-border-w));
  background: conic-gradient(from var(--ma-angle),
    var(--ma-grad-1), var(--ma-grad-2), var(--ma-grad-1));
  filter: drop-shadow(0 0 10px var(--ma-glow));
  animation: ma-rotate var(--ma-spin) linear infinite;
}
@keyframes ma-rotate { to { --ma-angle: 360deg; } }
```

Replace the static danger outline rule:

```css
.ma-box.ma-danger { outline: 2px solid var(--ma-danger); }
```

with a danger variant of the gradient (hotter colors, faster spin, stronger glow):

```css
.ma-box.ma-danger::before {
  background: conic-gradient(from var(--ma-angle),
    var(--ma-grad-danger-1), var(--ma-grad-danger-2), var(--ma-grad-danger-1));
  filter: drop-shadow(0 0 14px var(--ma-glow-danger));
  animation-duration: var(--ma-spin-danger);
}
```

Extend the reduced-motion block (from Task 3) to stop the rotation but keep a static gradient border:

```css
@media (prefers-reduced-motion: reduce) {
  .ma-box { animation: ma-fade 160ms ease-out both; }
  @keyframes ma-fade { from { opacity: 0; } to { opacity: 1; } }
  .ma-box::before { animation: none; }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npm test`
Expected: PASS — all green.

- [ ] **Step 5: Manual verification**

Run: `cd app && npm run tauri dev`
Trigger a **normal** approval/notification: observe a calm blue/cyan gradient sweeping around the box edge (~4s/loop) with a soft glow, fully visible (not clipped). Trigger a **dangerous** action (e.g. a `rm -rf` Bash command): observe the border is now red/orange, rotates noticeably faster and glows brighter — and there is no longer a flat static red outline. Confirm the dangerous Approve button is still briefly disabled (~1s). With reduced motion enabled, the border is a static gradient (no spin) and the box fades in.

- [ ] **Step 6: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat: rotating edge-gradient border, state-colored (calm normal / hot danger)"
```

---

## Self-Review

**Spec coverage:**
- Button standardization (OK/ask fill, neutral vars, hover/active) → Task 1. ✓
- Entrance pop + stage margin so nothing is clipped + measurement accuracy → Tasks 2 & 3. ✓
- Rotating edge gradient, normal vs danger color+speed, replace static outline, glow → Task 4. ✓
- `prefers-reduced-motion` fallback → Tasks 3 & 4. ✓
- All new colors as `--ma-*` vars → Tasks 1, 4. ✓
- Preserve cold-window sizing / decision semantics / danger Approve hold → unchanged `render.ts`; `main.ts` keeps synchronous measurement (Task 2). ✓

**Placeholder scan:** No TBD/TODO; every code/CSS block is complete. ✓

**Type/name consistency:** `STAGE`, `BOX_WIDTH`, `windowSizeForBox` defined in Task 2 and consumed identically in `main.ts`. CSS var names (`--ma-neutral-bg`, `--ma-glow-danger`, `--ma-angle`, `--ma-spin`) and keyframes (`ma-pop`, `ma-fade`, `ma-rotate`) are consistent across tasks. The 16px stage value appears in `layout.ts`, `theme.css` body padding, and `tauri.conf.json` (372 = 340 + 32) — flagged as a sync constraint in Global Constraints. ✓
