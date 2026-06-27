# Alert Themes (Phase 1B) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add four selectable alert themes — Glass HUD, Brutalist, Terminal/CRT, Big-icon panel — on top of Phase 1A's themeable default, switchable via a `theme` key in `config.toml`.

**Architecture:** A theme is a set of CSS overrides scoped by `[data-theme="<name>"]` on the document root. The daemon reads `config.toml`'s `theme` and includes it in every `ma://show` payload; `main.ts` writes it to `document.documentElement.dataset.theme`, so the matching `[data-theme]` CSS block re-skins the existing alert DOM. No DOM changes per theme except one shared, always-present (hidden) large-icon element the Big-icon-panel theme reveals.

**Tech Stack:** Rust (`classify` Config, Tauri daemon), TypeScript + vanilla DOM, vitest + happy-dom (text-based CSS contract tests), CSS custom properties + `[data-theme]` attribute selectors, `backdrop-filter`.

## Global Constraints

- Theme names (exact strings, used in config, payload, and CSS selectors): `default`, `glass`, `brutal`, `terminal`, `panel`. Default is `default`.
- Themes override the **existing** Phase 1A DOM contract — do not change `render.ts`'s structure except adding the shared `.ma-bigicon` element (Task 1). DOM: `.ma-box[data-category]` (+ `ma-danger`), `.ma-band` (`.ma-project`, `.ma-chip`>`.ma-chip-icon`, `.ma-close`), optional `.ma-reasons`, `.ma-glance`, optional `.ma-detail`, `.ma-actions` (`.ma-btn-allow`/`.ma-btn-deny`/`.ma-btn-ask`), `.ma-bigicon`.
- The category color (`--cat`), Peacock band tint (`--peacock`), pulse, and the gradient-border danger beacon all come from the base stylesheet — themes restyle around them, they do not re-implement them.
- happy-dom does not compute styles, so theme tests are **text-based regex guards** on `app/src/theme.css`.
- Keep all existing tests green (37 Rust + 25 frontend) and `tsc` clean.
- Category palette hexes (unchanged): git `#fab387` · run `#74c7ec` · edit `#cba6f7` · read `#89dceb` · web `#94e2d5` · ask `#89b4fa` · wait `#a6e3a1` · tool `#9399b2`; danger `#f38ba8` (+ amber `#fab387`).
- Commit after each task with the message in its final step.

---

## File structure
- `crates/classify/src/lib.rs` — `Config` gains a `theme: String` field (default `"default"`).
- `app/src-tauri/src/lib.rs` — pass `cfg.theme` into `TauriPresenter`.
- `app/src-tauri/src/presenter.rs` — `TauriPresenter` gains a `theme` field; payload gains `"theme"`.
- `app/src/render.ts` — `Payload` gains `theme?: string`; `renderBox` appends a hidden `.ma-bigicon`.
- `app/src/main.ts` — set `document.documentElement.dataset.theme` from the payload.
- `app/src/theme.css` — base `.ma-bigicon { display:none }` (Task 1) + one `[data-theme]` block per theme (Tasks 2–5).
- `app/src/render.test.ts`, `app/src/theme.test.ts` — tests.

---

## Task 1: Theme plumbing (config → payload → `data-theme` + shared big-icon element)

**Files:**
- Modify: `crates/classify/src/lib.rs`
- Modify: `app/src-tauri/src/presenter.rs`
- Modify: `app/src-tauri/src/lib.rs`
- Modify: `app/src/render.ts`, `app/src/main.ts`, `app/src/theme.css`
- Test: `crates/classify/src/lib.rs` (inline), `app/src/render.test.ts`

**Interfaces:**
- Produces: `Config.theme: String` (serde default `"default"`); payload key `"theme": <string>`; `Payload.theme?: string`; a `.ma-bigicon` element (a `<div>` holding the category SVG) appended to every `.ma-box`, `display:none` by default; `document.documentElement.dataset.theme` set on each show.

- [ ] **Step 1: Write the failing Rust test** — add to the `tests` module in `crates/classify/src/lib.rs`:

```rust
#[test]
fn config_theme_defaults_and_parses() {
    assert_eq!(Config::default().theme, "default");
    let cfg = Config::from_toml("theme = \"glass\"").unwrap();
    assert_eq!(cfg.theme, "glass");
}
```

- [ ] **Step 2: Run it — expect FAIL** — `cargo test -p classify config_theme_defaults_and_parses` → FAIL (`no field theme`).

- [ ] **Step 3: Add the field.** In `crates/classify/src/lib.rs`, add to the `Config` struct (after `suppress_in_vscode`):

```rust
    /// Alert theme name: one of "default", "glass", "brutal", "terminal", "panel".
    #[serde(default = "default_theme")]
    pub theme: String,
```

Add the default fn (near `default_suppress_in_vscode`):

```rust
fn default_theme() -> String { "default".to_string() }
```

In `impl Default for Config`, add `theme: default_theme(),` to the struct literal.

- [ ] **Step 4: Run it — expect PASS** — `cargo test -p classify` → all pass.

- [ ] **Step 5: Thread theme into the payload.** In `app/src-tauri/src/presenter.rs`, add a field to `TauriPresenter`:

```rust
    /// Mirror of `Config::theme` — emitted with each payload so the webview can set data-theme.
    pub theme: String,
```

In the `present` async block, capture it before the payload and add the key. Change the start of the closure body where `suppress_in_vscode` is cloned to also clone the theme:

```rust
        let theme = self.theme.clone();
```

and add to the `json!({ ... })` payload (after `"peacockColor"`):

```rust
            "theme": theme,
```

- [ ] **Step 6: Construct it with the config value.** In `app/src-tauri/src/lib.rs`, where `TauriPresenter { app: handle, suppress_in_vscode: cfg.suppress_in_vscode }` is built, add the theme:

```rust
            let presenter = Arc::new(TauriPresenter {
                app: handle,
                suppress_in_vscode: cfg.suppress_in_vscode,
                theme: cfg.theme.clone(),
            });
```

- [ ] **Step 7: Build the backend** — `cargo build -p app` → compiles. Then `cargo test` (repo root) → all pass.

- [ ] **Step 8: Write the failing frontend test** — add to `app/src/render.test.ts`:

```ts
it("includes a hidden big-icon element carrying the category icon", () => {
  const el = renderBox({ ...base, category: "git" }, () => {});
  const big = el.querySelector(".ma-bigicon");
  expect(big).toBeTruthy();
  expect(big!.querySelector("svg")).toBeTruthy(); // reuses the category icon
});
```

- [ ] **Step 9: Run it — expect FAIL** — in `app/`: `npm test -- render` → FAIL (`.ma-bigicon` not found).

- [ ] **Step 10: Implement.** In `app/src/render.ts`:

(a) Extend the `Payload` type — add `theme?: string;` alongside `peacockColor`.

(b) In `renderBox`, place this **immediately after the `box.dataset.category = meta.icon;` line** (near the top, before the early `return` paths for notification/question, so every box gets it). The big icon is `display:none` in all themes except `panel`, which places it by grid, so its DOM position does not matter:

```ts
  // Shared large category icon — hidden by default; the "panel" theme reveals it.
  const big = document.createElement("div");
  big.className = "ma-bigicon";
  big.innerHTML = svgIcon(meta.icon);
  box.appendChild(big);
```

(`svgIcon` and `meta` already exist at that point.)

- [ ] **Step 11: Set `data-theme` in `main.ts`.** In `app/src/main.ts`, inside the `ma://show` listener, right after `const box = renderBox(...)`:

```ts
  document.documentElement.dataset.theme = e.payload.theme || "default";
```

- [ ] **Step 12: Base CSS hides the big icon.** In `app/src/theme.css`, add after the category palette block:

```css
/* Shared large category icon — only the "panel" theme shows it. */
.ma-bigicon { display: none; }
```

- [ ] **Step 13: Run tests + typecheck** — in `app/`: `npm test` then `npx tsc --noEmit`; and `cargo test` at root. All PASS.

- [ ] **Step 14: Commit**

```bash
git add crates/classify/src/lib.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs app/src/render.ts app/src/main.ts app/src/theme.css app/src/render.test.ts
git commit -m "feat(themes): plumb a theme setting into the payload + data-theme, add shared big-icon element"
```

---

## Task 2: Glass HUD theme

**Files:** Modify `app/src/theme.css`; Test `app/src/theme.test.ts`.

**Interfaces:** Consumes the `[data-theme]` mechanism + DOM from Task 1.

- [ ] **Step 1: Write the failing CSS-contract test** — add to `app/src/theme.test.ts`:

```ts
describe("theme.css glass theme", () => {
  it("frosts the box and keeps a translucent background", () => {
    expect(css).toMatch(/\[data-theme="glass"\]\s+\.ma-box[^{]*\{[^}]*backdrop-filter/);
    expect(css).toMatch(/\[data-theme="glass"\][^{]*\{[^}]*--ma-bg:\s*rgba/);
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — `npm test -- theme` → FAIL.

- [ ] **Step 3: Add the theme block** to the end of `app/src/theme.css`:

```css
/* ===================== THEME: Glass HUD ===================== */
[data-theme="glass"] {
  --ma-bg: rgba(30, 30, 46, .45);
  --ma-radius: 16px;
}
[data-theme="glass"] .ma-box {
  border-width: 1.5px;
  border-color: color-mix(in srgb, var(--cat) 70%, transparent);
  backdrop-filter: blur(16px) saturate(1.2);
  -webkit-backdrop-filter: blur(16px) saturate(1.2);
}
[data-theme="glass"] .ma-band {
  background: color-mix(in srgb, var(--peacock) 26%, transparent);
  border-bottom-color: color-mix(in srgb, var(--peacock) 30%, transparent);
}
[data-theme="glass"] .ma-detail {
  background: rgba(0, 0, 0, .25);
}
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- theme`, then `npm test` (full) → PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat(themes): Glass HUD theme"
```

---

## Task 3: Brutalist theme

**Files:** Modify `app/src/theme.css`; Test `app/src/theme.test.ts`.

- [ ] **Step 1: Failing test** — add to `app/src/theme.test.ts`:

```ts
describe("theme.css brutalist theme", () => {
  it("uses a solid color header bar and squared, uppercase styling", () => {
    expect(css).toMatch(/\[data-theme="brutal"\]\s+\.ma-band[^{]*\{[^}]*background:\s*var\(--cat\)/);
    expect(css).toMatch(/\[data-theme="brutal"\]\s+\.ma-glance[^{]*\{[^}]*text-transform:\s*uppercase/);
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — `npm test -- theme`.

- [ ] **Step 3: Add the theme block** to `app/src/theme.css`:

```css
/* ===================== THEME: Brutalist ===================== */
[data-theme="brutal"] {
  --ma-bg: #111111; --ma-fg: #ffffff;
  --ma-radius: 4px; --ma-border-w: 3px;
}
[data-theme="brutal"] .ma-box { border-color: #111111; }
[data-theme="brutal"] .ma-band {
  background: var(--cat); border-bottom: 3px solid #111111; border-radius: 0;
}
[data-theme="brutal"] .ma-project,
[data-theme="brutal"] .ma-chip { color: #111111; }
[data-theme="brutal"] .ma-chip { background: rgba(0,0,0,.12); }
[data-theme="brutal"] .ma-close { color: #111111; }
[data-theme="brutal"] .ma-glance {
  font-weight: 800; text-transform: uppercase;
  font-size: calc(28px * var(--ma-text-scale)); line-height: 1.02;
}
[data-theme="brutal"] .ma-detail { background: transparent; border: 2px solid #ffffff; }
[data-theme="brutal"] .ma-btn {
  border-radius: 0; border: 2px solid #ffffff; font-weight: 800; text-transform: uppercase;
}
[data-theme="brutal"] .ma-btn-allow { background: var(--cat); color: #111111; }
[data-theme="brutal"] .ma-btn-deny,
[data-theme="brutal"] .ma-btn-ask { background: #111111; color: #ffffff; }
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- theme`, then `npm test`.

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat(themes): Brutalist theme"
```

---

## Task 4: Terminal / CRT theme

**Files:** Modify `app/src/theme.css`; Test `app/src/theme.test.ts`.

- [ ] **Step 1: Failing test** — add to `app/src/theme.test.ts`:

```ts
describe("theme.css terminal theme", () => {
  it("adds scanlines and window dots and a prompt", () => {
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-box::after[^{]*\{[^}]*repeating-linear-gradient/);
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-band::before/);
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-detail::before[^{]*\{[^}]*content:\s*"\$ "/);
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — `npm test -- theme`.

- [ ] **Step 3: Add the theme block** to `app/src/theme.css`:

```css
/* ===================== THEME: Terminal / CRT ===================== */
[data-theme="terminal"] {
  --ma-bg: #0b0e0b; --ma-fg: #b9f5c0; --ma-radius: 7px;
  --ma-font: var(--ma-mono);
  --ma-neutral-bg: transparent; --ma-neutral-fg: #b9f5c0;
}
[data-theme="terminal"] .ma-box { border-color: #1d3a1d; }
[data-theme="terminal"] .ma-box::after {            /* scanline overlay */
  content: ""; position: absolute; inset: 0; pointer-events: none; border-radius: inherit;
  background: repeating-linear-gradient(rgba(0,0,0,0) 0 2px, rgba(0,0,0,.22) 2px 3px);
}
[data-theme="terminal"] .ma-band {
  background: #0d130d; border-bottom-color: #1d3a1d;
}
[data-theme="terminal"] .ma-band::before {          /* window traffic-light dots */
  content: ""; flex: none; width: 9px; height: 9px; border-radius: 50%;
  background: #ff5f56; box-shadow: 15px 0 #ffbd2e, 30px 0 #27c93f; margin-right: 34px;
}
[data-theme="terminal"] .ma-project { color: #7fcf86; }
[data-theme="terminal"] .ma-detail { background: rgba(0,0,0,.35); color: #9be9a6; }
[data-theme="terminal"] .ma-detail::before { content: "$ "; color: var(--cat); }
[data-theme="terminal"] .ma-btn {
  border: 1px solid #2c5c30; background: transparent; color: #b9f5c0;
}
[data-theme="terminal"] .ma-btn-allow { background: var(--cat); color: #0b0e0b; border-color: var(--cat); }
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- theme`, then `npm test`.

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat(themes): Terminal/CRT theme"
```

---

## Task 5: Big-icon panel theme

**Files:** Modify `app/src/theme.css`; Test `app/src/theme.test.ts`.

**Interfaces:** Consumes the `.ma-bigicon` element from Task 1.

- [ ] **Step 1: Failing test** — add to `app/src/theme.test.ts`:

```ts
describe("theme.css panel theme", () => {
  it("makes the box a grid and reveals the big icon in a colored left column", () => {
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-box[^{]*\{[^}]*display:\s*grid/);
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-bigicon[^{]*\{[^}]*display:\s*grid/);
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-bigicon[^{]*\{[^}]*background:\s*var\(--cat\)/);
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — `npm test -- theme`.

- [ ] **Step 3: Add the theme block** to `app/src/theme.css`:

```css
/* ===================== THEME: Big-icon panel ===================== */
/* overflow:hidden clips the big icon to the rounded corners; the gradient-border danger
   beacon paints inside the border box, so it is NOT clipped (and box-shadow glow renders
   outside regardless), so the pulse and beacon still show. */
[data-theme="panel"] .ma-box {
  display: grid; grid-template-columns: 64px 1fr; align-items: stretch; overflow: hidden;
}
[data-theme="panel"] .ma-bigicon {
  display: grid; place-items: center; grid-column: 1; grid-row: 1 / -1;
  background: var(--cat); color: #11111b;
}
[data-theme="panel"] .ma-bigicon svg { width: 30px; height: 30px; }
[data-theme="panel"] .ma-band,
[data-theme="panel"] .ma-reasons,
[data-theme="panel"] .ma-glance,
[data-theme="panel"] .ma-detail,
[data-theme="panel"] .ma-actions { grid-column: 2; }
[data-theme="panel"] .ma-band { background: transparent; border-radius: 0; border-bottom: 1px solid color-mix(in srgb, var(--peacock) 30%, transparent); }
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- theme`, then `npm test`.

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat(themes): Big-icon panel theme"
```

---

## Manual verification (after all tasks)

Themes only render under a real browser engine (happy-dom can't), so verify visually with the same harness method used for Phase 1A:

- [ ] Create a throwaway `app/verify-themes.html` + `app/verify-themes.ts` that imports `./src/theme.css` and `renderBox`, sets `document.documentElement.dataset.theme` to each theme in turn (or renders one row per theme on separate pages), and renders a git approval + a danger box per theme.
- [ ] `npm run dev` (or rely on the running `tauri dev`), screenshot each theme with headless Edge (`msedge --headless=new --screenshot=...`), and confirm: Glass frosts/translucent with a luminous edge; Brutalist is flat with a solid color header bar + uppercase; Terminal shows scanlines, three window dots, and a `$` prompt; Panel shows a colored left column with the big category icon. In every theme, confirm the **danger beacon** still rotates at the edge and the **pulse** still breathes.
- [ ] Delete the harness files afterward (do not commit them).
- [ ] Optionally set `theme = "glass"` (etc.) in `%APPDATA%\mouse-alerts\config.toml`, restart the app, and trigger the tray Test box to confirm end-to-end selection.

---

## Self-review notes (done during planning)

- **Spec coverage:** spec §4.2 lists the 5 themes — Default (1A) + Glass/Brutalist/Terminal/Panel (Tasks 2–5); §4.1 shared-skin architecture → Task 1 (`data-theme` + payload). Theme-applies-to-settings-window is Phase 2 (out of scope here; the `data-theme`-on-root mechanism is reused there).
- **Type consistency:** theme strings `default/glass/brutal/terminal/panel` are identical across `Config.theme` default, the payload, `Payload.theme`, `main.ts`, and every `[data-theme]` selector. The `.ma-bigicon` class is produced in Task 1 and consumed only by Task 5.
- **Known caveat (not a blocker):** under Glass, the danger gradient-border's opaque `padding-box` fill uses `--ma-bg` (now translucent), so the rotating gradient may faintly show through the interior on a danger+glass box — acceptable for the glass aesthetic; flag at visual verification if it reads poorly.
- **Out of scope:** the theme **picker UI** (settings window) is Phase 2; Phase 1B selects via `config.toml`.
```
