# Settings Window Shell (Phase 2A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A PIA-style tray-anchored settings panel that opens on tray left-click, points at the tray with a tail, hides when it loses focus, and wears the current theme — with the command-center + drawer-header layout in place (controls wired in Phase 2B).

**Architecture:** A second Tauri window `settings` loads its own page (`settings.html` → `settings.ts`), built via Vite multi-page. Tray left-click toggles it; a pure positioning function places it above the tray from the monitor work area; a Rust window-blur handler hides it. The panel reuses the theme system: `settings.ts` asks the daemon for the current theme (`get_theme` command) and sets `document.documentElement.dataset.theme`, so the existing `[data-theme]` CSS skins it. This plan builds the shell + layout only; toggles/sliders/sound are Phase 2B.

**Tech Stack:** Rust (Tauri 2 tray + windows), TypeScript + vanilla DOM, Vite multi-page, vitest + happy-dom, CSS (reuses `theme.css` variables).

## Global Constraints

- New window label: `settings`. It is frameless, transparent, `shadow:false`, `skipTaskbar:true`, `resizable:false`, `visible:false`, and **focusable** (so blur-to-hide works).
- The panel is **theme-reactive**: it sets `document.documentElement.dataset.theme` from the daemon's `config.theme` (same theme names as Phase 1B: `default/glass/brutal/terminal/panel`).
- Tray: **left-click toggles the panel**; the existing right-click menu (Test box / Quit) stays as a fallback.
- The panel auto-hides when it loses focus (clicking elsewhere closes it).
- Reuse `theme.css` custom properties for colors/fonts; do not fork the palette.
- Keep all existing tests green (38 Rust + 30 frontend) and `tsc` clean.
- Commit after each task with the message in its final step.

---

## File structure
- `app/settings.html` — **new** entry page for the settings window.
- `app/src/settings.ts` — **new** builds the panel DOM, sets `data-theme`.
- `app/src/settings-ui.ts` — **new** pure `buildPanel(): HTMLElement` (testable structure).
- `app/src/settings.css` — **new** panel-specific layout (imports nothing; relies on `theme.css` vars loaded by settings.ts).
- `app/vite.config.ts` — add multi-page `build.rollupOptions.input`.
- `app/src-tauri/tauri.conf.json` — add the `settings` window.
- `app/src-tauri/capabilities/settings.json` — **new** capability for the `settings` window.
- `app/src-tauri/src/lib.rs` — tray left-click toggle + blur-to-hide wiring; register `get_theme`.
- `app/src-tauri/src/settings_window.rs` — **new** pure positioning fn + show/hide/toggle helpers + `get_theme` command.
- Tests: `app/src/settings-ui.test.ts`, `app/src-tauri/src/settings_window.rs` (inline).

---

## Task 1: Declare the settings window (Vite multi-page + window config + capability + stub page)

**Files:**
- Create: `app/settings.html`, `app/src/settings.ts`
- Modify: `app/vite.config.ts`, `app/src-tauri/tauri.conf.json`
- Create: `app/src-tauri/capabilities/settings.json`

**Interfaces:**
- Produces: a `settings` window loading `settings.html`; `settings.ts` runs on load. No tests (config + manual build verification).

- [ ] **Step 1: Create the entry page** `app/settings.html`:

```html
<!doctype html>
<html lang="en">
  <head><meta charset="UTF-8" /><title>Mouse Alerts settings</title></head>
  <body>
    <div id="panel-root"></div>
    <script type="module" src="/src/settings.ts"></script>
  </body>
</html>
```

- [ ] **Step 2: Create a stub `app/src/settings.ts`** (replaced in Task 4):

```ts
import "./theme.css";
import "./settings.css";
// Phase 2A shell — panel UI is added in Task 4.
document.getElementById("panel-root")!.textContent = "settings";
```

- [ ] **Step 3: Create `app/src/settings.css`** (placeholder; filled in Task 4):

```css
html, body { margin: 0; background: transparent; overflow: hidden; }
```

- [ ] **Step 4: Vite multi-page.** In `app/vite.config.ts`, add to the returned config object (alongside `clearScreen`/`server`):

```ts
  build: {
    rollupOptions: {
      input: {
        main: "index.html",
        settings: "settings.html",
      },
    },
  },
```

- [ ] **Step 5: Declare the window.** In `app/src-tauri/tauri.conf.json`, add a second object to `app.windows` (after the `box` window object):

```json
      {
        "label": "settings",
        "url": "settings.html",
        "width": 380,
        "height": 560,
        "decorations": false,
        "transparent": true,
        "shadow": false,
        "alwaysOnTop": true,
        "skipTaskbar": true,
        "resizable": false,
        "visible": false,
        "focus": false
      }
```

- [ ] **Step 6: Add the capability** `app/src-tauri/capabilities/settings.json`:

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "settings",
  "description": "Capability for the settings window",
  "windows": ["settings"],
  "permissions": ["core:default"]
}
```

- [ ] **Step 7: Build to verify** — from `app/`: `npm run build` (runs `tsc && vite build`) → succeeds and emits both `dist/index.html` and `dist/settings.html`. Then `cargo build -p app` → compiles.

- [ ] **Step 8: Commit**

```bash
git add app/settings.html app/src/settings.ts app/src/settings.css app/vite.config.ts app/src-tauri/tauri.conf.json app/src-tauri/capabilities/settings.json
git commit -m "feat(settings): declare the settings window (vite multi-page + capability)"
```

---

## Task 2: Tray left-click toggles the panel, anchored above the tray

**Files:**
- Create: `app/src-tauri/src/settings_window.rs`
- Modify: `app/src-tauri/src/lib.rs`
- Test: `app/src-tauri/src/settings_window.rs` (inline)

**Interfaces:**
- Produces: `pub fn anchor_top_left(work: (i32, i32, i32, i32), panel: (u32, u32), margin: i32) -> (i32, i32)` — given a monitor work area `(left, top, right, bottom)`, the panel `(width, height)`, and a `margin`, returns the window top-left so the panel sits in the bottom-right corner with `margin` to the right and bottom edges (clamped so it never goes past the work-area left/top). Also `pub fn toggle_settings(app: &tauri::AppHandle)` (show-anchored if hidden, hide if visible) and `pub fn show_settings(app: &tauri::AppHandle)`.

- [ ] **Step 1: Write the failing test** — create `app/src-tauri/src/settings_window.rs`:

```rust
//! Tray-anchored settings panel: positioning + show/hide/toggle.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_bottom_right_with_margin() {
        // work area 0,0..1920,1040 (taskbar ~40px), panel 380x560, margin 12
        let (x, y) = anchor_top_left((0, 0, 1920, 1040), (380, 560), 12);
        assert_eq!(x, 1920 - 380 - 12);
        assert_eq!(y, 1040 - 560 - 12);
    }

    #[test]
    fn clamps_to_work_area_top_left_on_tiny_screens() {
        let (x, y) = anchor_top_left((0, 0, 300, 300), (380, 560), 12);
        assert_eq!(x, 0);
        assert_eq!(y, 0);
    }
}
```

- [ ] **Step 2: Run — expect FAIL** — `cargo test -p app anchor` → FAIL (function missing; add `mod settings_window;` to `lib.rs` now so it compiles to a real failure).

- [ ] **Step 3: Implement** the positioning fn + helpers in `app/src-tauri/src/settings_window.rs`:

```rust
use tauri::{Manager, PhysicalPosition};

/// Top-left for the panel window so it sits in the work area's bottom-right corner.
pub fn anchor_top_left(work: (i32, i32, i32, i32), panel: (u32, u32), margin: i32) -> (i32, i32) {
    let (left, top, right, bottom) = work;
    let x = (right - panel.0 as i32 - margin).max(left);
    let y = (bottom - panel.1 as i32 - margin).max(top);
    (x, y)
}

/// Work area of the monitor under the cursor (falls back to primary), excluding the taskbar.
/// Tauri exposes full monitor bounds, not the work area, so we approximate the taskbar with a
/// fixed inset on the edge nearest the tray (bottom on Windows). Refine later with the Win32
/// SPI_GETWORKAREA if needed.
fn cursor_work_area(app: &tauri::AppHandle) -> (i32, i32, i32, i32) {
    const TASKBAR: i32 = 48;
    let m = app
        .cursor_position()
        .ok()
        .and_then(|c| {
            app.available_monitors().ok().and_then(|ms| {
                ms.into_iter().find(|m| {
                    let p = m.position();
                    let s = m.size();
                    c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64
                        && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
                })
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = m {
        let p = m.position();
        let s = m.size();
        (p.x, p.y, p.x + s.width as i32, p.y + s.height as i32 - TASKBAR)
    } else {
        (0, 0, 1920, 1040)
    }
}

pub fn show_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let work = cursor_work_area(app);
        let size = win.outer_size().unwrap_or(tauri::PhysicalSize::new(380, 560));
        let (x, y) = anchor_top_left(work, (size.width, size.height), 12);
        let _ = win.set_position(PhysicalPosition::new(x, y));
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn toggle_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            show_settings(app);
        }
    }
}
```

- [ ] **Step 4: Run — expect PASS** — `cargo test -p app anchor` → PASS.

- [ ] **Step 5: Wire the tray.** In `app/src-tauri/src/lib.rs`: add `mod settings_window;` near the other mods (if not added in Step 2). Add `use tauri::tray::{TrayIconBuilder, TrayIconEvent};` (extend the existing tray import). On the `TrayIconBuilder`, disable menu-on-left-click and handle clicks — replace the existing `TrayIconBuilder::new()....build(app)?;` chain with:

```rust
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, button_state: tauri::tray::MouseButtonState::Up, .. } = event {
                        settings_window::toggle_settings(tray.app_handle());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "test" => show_test_box(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
```

- [ ] **Step 6: Build + full tests** — `cargo build -p app`; `cargo test` (root) → all PASS.

- [ ] **Step 7: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs
git commit -m "feat(settings): tray left-click toggles the panel, anchored above the tray"
```

---

## Task 3: Auto-hide the panel when it loses focus

**Files:** Modify `app/src-tauri/src/lib.rs`.

**Interfaces:** Consumes the `settings` window from Task 1.

- [ ] **Step 1: Implement.** In `app/src-tauri/src/lib.rs`, inside `setup`, after the tray is built and after the box warm-up, register a window-event handler that hides `settings` on blur:

```rust
            if let Some(settings) = app.get_webview_window("settings") {
                let s = settings.clone();
                settings.on_window_event(move |event| {
                    if let tauri::WindowEvent::Focused(false) = event {
                        let _ = s.hide();
                    }
                });
            }
```

- [ ] **Step 2: Build** — `cargo build -p app` → compiles.

- [ ] **Step 3: Manual verify** — run `npm run tauri dev`; left-click the tray icon → the (stub) settings window appears bottom-right; click elsewhere → it hides; left-click the tray again → toggles. (The window shows "settings" placeholder text until Task 4.)

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/src/lib.rs
git commit -m "feat(settings): auto-hide the panel when it loses focus"
```

---

## Task 4: The panel UI shell (command center + drawer headers, theme-reactive)

**Files:**
- Create: `app/src/settings-ui.ts`
- Modify: `app/src/settings.ts`, `app/src/settings.css`
- Modify: `app/src-tauri/src/settings_window.rs` (add `get_theme` command), `app/src-tauri/src/lib.rs` (register it)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Produces: `export function buildPanel(): HTMLElement` returning the panel DOM: a `.sp-panel` containing `.sp-tail`, a `.sp-head` (logo + "Mouse Alerts" + status), a `.sp-cc` command center (a `.sp-master` toggle row + a `.sp-tiles` row), and four collapsible `.sp-drawer` headers (General, Appearance, Attention, Safety). Controls are inert in 2A. Rust `#[tauri::command] get_theme(app) -> String` returns `config.theme` (read once at startup and stored in Tauri state).

- [ ] **Step 1: Write the failing test** — create `app/src/settings-ui.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { buildPanel } from "./settings-ui";

describe("buildPanel", () => {
  it("renders the command center and four drawer headers", () => {
    const el = buildPanel();
    expect(el.querySelector(".sp-head")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".sp-master")).toBeTruthy();
    expect(el.querySelectorAll(".sp-tiles .sp-tile").length).toBeGreaterThanOrEqual(3);
    const drawers = [...el.querySelectorAll(".sp-drawer .sp-drawer-title")].map((d) => d.textContent);
    expect(drawers).toEqual(["General", "Appearance", "Attention", "Safety"]);
    expect(el.querySelector(".sp-tail")).toBeTruthy();
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — in `app/`: `npm test -- settings-ui` → FAIL (module missing).

- [ ] **Step 3: Implement `app/src/settings-ui.ts`:**

```ts
// Pure builder for the settings panel shell. Controls are inert here (wired in Phase 2B).
const DRAWERS = ["General", "Appearance", "Attention", "Safety"];
const TILES = ["Pause", "Mute", "Test"];

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";

  const tail = document.createElement("div");
  tail.className = "sp-tail";
  panel.appendChild(tail);

  const head = document.createElement("div");
  head.className = "sp-head";
  head.innerHTML =
    `<span class="sp-logo"></span>` +
    `<span class="sp-title">Mouse Alerts</span>` +
    `<span class="sp-status">Listening</span>`;
  panel.appendChild(head);

  const cc = document.createElement("div");
  cc.className = "sp-cc";
  const master = document.createElement("div");
  master.className = "sp-master";
  master.innerHTML = `<span class="sp-master-label">Alerts Active</span><span class="sp-master-tog"></span>`;
  cc.appendChild(master);
  const tiles = document.createElement("div");
  tiles.className = "sp-tiles";
  for (const t of TILES) {
    const tile = document.createElement("div");
    tile.className = "sp-tile";
    tile.textContent = t;
    tiles.appendChild(tile);
  }
  cc.appendChild(tiles);
  panel.appendChild(cc);

  for (const name of DRAWERS) {
    const d = document.createElement("div");
    d.className = "sp-drawer";
    const h = document.createElement("div");
    h.className = "sp-drawer-head";
    h.innerHTML = `<span class="sp-drawer-title">${name}</span><span class="sp-chevron">›</span>`;
    d.appendChild(h);
    panel.appendChild(d);
  }
  return panel;
}
```

- [ ] **Step 4: Run — expect PASS** — `npm test -- settings-ui` → PASS.

- [ ] **Step 5: Add `get_theme` command.** In `app/src-tauri/src/settings_window.rs`, add a theme holder + command:

```rust
/// The configured theme, stored at startup so the settings webview can read it.
pub struct ThemeName(pub String);

#[tauri::command]
pub fn get_theme(theme: tauri::State<ThemeName>) -> String {
    theme.0.clone()
}
```

In `app/src-tauri/src/lib.rs`: after `load_config()`, `app.manage(settings_window::ThemeName(cfg.theme.clone()));`, and add `settings_window::get_theme` to the `generate_handler!` list.

- [ ] **Step 6: Wire the frontend.** Replace `app/src/settings.ts` with:

```ts
import "./theme.css";
import "./settings.css";
import { buildPanel } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";

invoke<string>("get_theme")
  .then((t) => { document.documentElement.dataset.theme = t || "default"; })
  .catch(() => { document.documentElement.dataset.theme = "default"; });

document.getElementById("panel-root")!.replaceChildren(buildPanel());
```

- [ ] **Step 7: Style the panel.** Replace `app/src/settings.css` with a layout that reuses `theme.css` vars (`--ma-bg`, `--ma-fg`, `--cat`-independent neutral palette). Use a fixed dark panel with rounded corners, the command center, drawer rows, and a tail at the bottom-right:

```css
html, body { margin: 0; background: transparent; overflow: hidden; font-family: var(--ma-font, "Segoe UI", system-ui, sans-serif); }
body { padding: 14px; box-sizing: border-box; color: var(--ma-fg, #e6e6f0); }
.sp-panel { position: relative; background: #191925; border: 1px solid #2c2c3e; border-radius: 16px; box-shadow: 0 14px 40px rgba(0,0,0,.55); overflow: hidden; }
.sp-tail { position: absolute; bottom: -8px; right: 34px; width: 18px; height: 18px; background: #191925; border-right: 1px solid #2c2c3e; border-bottom: 1px solid #2c2c3e; transform: rotate(45deg); }
.sp-head { display: flex; align-items: center; gap: 10px; padding: 13px 15px; border-bottom: 1px solid #2c2c3e; }
.sp-logo { width: 26px; height: 26px; border-radius: 8px; background: conic-gradient(from 0deg, #89b4fa, #cba6f7, #fab387, #89b4fa); }
.sp-title { font-size: 15px; font-weight: 700; flex: 1; }
.sp-status { font-size: 11px; color: #a6e3a1; }
.sp-cc { margin: 10px 13px; background: #1d1d2b; border: 1px solid #2c2c3e; border-radius: 13px; padding: 12px; }
.sp-master { display: flex; align-items: center; }
.sp-master-label { font-size: 15px; font-weight: 700; flex: 1; }
.sp-master-tog { width: 42px; height: 24px; border-radius: 14px; background: #a6e3a1; position: relative; }
.sp-master-tog::after { content: ""; position: absolute; top: 3px; left: 21px; width: 18px; height: 18px; border-radius: 50%; background: #10241a; }
.sp-tiles { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-top: 11px; }
.sp-tile { background: #21212f; border: 1px solid #2c2c3e; border-radius: 10px; padding: 10px 4px; text-align: center; font-size: 11px; color: #cdd0e6; cursor: pointer; }
.sp-tile:hover { background: #272738; }
.sp-drawer { border-top: 1px solid #23232f; }
.sp-drawer-head { display: flex; align-items: center; padding: 13px 16px; cursor: pointer; }
.sp-drawer-title { font-size: 13.5px; font-weight: 600; flex: 1; }
.sp-chevron { color: #8a8a9a; }
```

- [ ] **Step 8: Tests + build** — `npm test` (full) + `npx tsc --noEmit`; `cargo test` (root). All PASS.

- [ ] **Step 9: Manual verify** — `npm run tauri dev`, left-click tray → the panel shows the command center + four drawer headers, styled, bottom-right with a tail; set `theme = "terminal"` in `%APPDATA%\mouse-alerts\config.toml` and relaunch → the panel takes on that theme's `[data-theme]` styling.

- [ ] **Step 10: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts app/src/settings.ts app/src/settings.css app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs
git commit -m "feat(settings): panel shell — command center + drawer headers, theme-reactive"
```

---

## Manual verification (after all tasks)
- [ ] Left-click tray → panel appears anchored bottom-right with a tail; right-click tray → the old menu (Test box / Quit) still works.
- [ ] Click outside the panel → it hides. Left-click tray again → toggles open/closed.
- [ ] Command center (master toggle + Pause/Mute/Test tiles) and four drawer headers render and are styled. (They are inert in 2A.)
- [ ] Change `config.toml` `theme` and relaunch → the panel re-skins (theme-reactive). Note: `[data-theme]` blocks were authored for the alert DOM; panel-specific theming polish can be added in 2B if a theme reads poorly on the panel.
- [ ] The alert box still works (tray Test box / real hooks) — the second window didn't disturb it.

---

## Self-review notes (done during planning)
- **Spec coverage:** spec §5.1 (tray-anchored, frameless, left-click toggle, auto-hide on blur, theme-reactive) → Tasks 1–4; §5.2 layout (command center + collapsible drawers) → Task 4 shell. Settings persistence, the actual toggles/sliders, the theme picker, and sound are **Phase 2B** (next plan).
- **Type consistency:** window label `settings` and theme names match Phase 1B. `anchor_top_left`/`toggle_settings`/`show_settings`/`get_theme`/`ThemeName` are defined in Task 2/4 and used in `lib.rs`.
- **Known caveat:** work-area detection approximates the taskbar with a 48px inset (Tauri exposes full monitor bounds, not the work area); refine with Win32 `SPI_GETWORKAREA` if the panel sits wrong on unusual taskbar setups.
- **Out of scope (2B):** `get_settings`/`set_setting`/`open_config`/`set_paused`/`quit_app` commands, live-apply of theme/reduce-motion/text-scale to the alert window, sound-on-alert, and making the drawers expand/collapse with real controls.
```
