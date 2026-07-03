# Game Mode Surfacing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Game mode one click away — a command-center toggle in the tray panel and a checkmark item in the tray right-click menu, both driving the same `classify::Config.game_mode`.

**Architecture:** Frontend-only relocation of the existing toggle (the generic `data-setting` binding follows it), plus a Rust `CheckMenuItem` in the tray menu whose state syncs both ways: panel changes rebuild the tray menu; tray changes persist the config and emit `ma://settings-changed`, which the panel webview (alive across shows) answers by re-fetching settings.

**Tech Stack:** TypeScript (vanilla, Vitest), Rust (Tauri v2 tray/menu API), spec at `docs/superpowers/specs/2026-07-03-game-mode-surfacing-design.md`.

## Global Constraints

- Work on branch `feat/game-mode-surfacing` off `main`.
- Move the toggle, do NOT duplicate it — `settings.ts:242` reads game-mode state via singular `querySelector`.
- Tooltip copy (exact): `Playing a game? Alerts never pause media or touch your fullscreen window while this is on (the Media drawer's pause and exit-fullscreen options are ignored, and AI reply suggestions pause to keep the GPU free).`
- Rebuild the daemon only with `cd app && npx tauri build --no-bundle`, never plain cargo; stop the running daemon first (`Get-Process app | Stop-Process -Force`).
- Commit after each task; do not push.

---

### Task 1: Move Game mode into the command center (frontend)

**Files:**
- Modify: `app/src/settings-ui.ts` (TIPS.gameMode ~line 38, Media drawer ~line 77, command center ~lines 137-145)
- Test: `app/src/settings-ui.test.ts` (media tests ~lines 34-52)

**Interfaces:**
- Consumes: existing `toggle(setting)` / `info(text)` builders in settings-ui.ts.
- Produces: a `.sp-cc .sp-toggle[data-setting="game_mode"]` element; Media drawer no longer contains that toggle. Task 2's Rust work is independent of this DOM.

- [ ] **Step 1: Update the tests to expect the new placement**

In `app/src/settings-ui.test.ts`, replace the `"renders the three media-action toggles"` test (lines 35-40) with:

```typescript
  it("renders the two media-action toggles in the Media drawer", () => {
    const el = buildPanel();
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector(`.sp-toggle[data-setting="${key}"]`), key).toBeTruthy();
    }
  });

  it("puts the game-mode toggle in the command center, not the Media drawer", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-cc .sp-toggle[data-setting="game_mode"]')).toBeTruthy();
    const media = [...el.querySelectorAll<HTMLElement>(".sp-drawer")].find(
      (d) => d.querySelector(".sp-drawer-title")?.textContent === "Media");
    expect(media).toBeTruthy();
    expect(media!.querySelector('[data-setting="game_mode"]')).toBeNull();
  });
```

- [ ] **Step 2: Run tests to verify the new one fails**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL — `.sp-cc .sp-toggle[data-setting="game_mode"]` is null (toggle still in the drawer).

- [ ] **Step 3: Implement the move in settings-ui.ts**

Reword the tip (line 38):

```typescript
  gameMode: "Playing a game? Alerts never pause media or touch your fullscreen window while this is on (the Media drawer's pause and exit-fullscreen options are ignored, and AI reply suggestions pause to keep the GPU free).",
```

Delete this line from the Media drawer body (line 77):

```typescript
      row("Game mode", toggle("game_mode"), TIPS.gameMode) +
```

Add a fifth master row in `buildPanel()`'s command center, after the "Hide in VS Code" div (line 143-144) and before the closing `` `</div>` ``:

```typescript
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Game mode${info(TIPS.gameMode)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="game_mode" data-type="toggle"></button></div>` +
```

- [ ] **Step 4: Run frontend tests and typecheck**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: all pass (the existing `setGameModeLock` tests stay green — the lock targets the Media rows, not the toggle's location).

- [ ] **Step 5: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts docs/superpowers/specs/2026-07-03-game-mode-surfacing-design.md docs/superpowers/plans/2026-07-03-game-mode-surfacing.md
git commit -m "feat(panel): move Game mode toggle into the command center"
```

---

### Task 2: Tray-menu Game mode check item with two-way sync (Rust + listener)

**Files:**
- Modify: `app/src-tauri/src/updater.rs` (`tray_labels` line 46, tests lines 208-217)
- Modify: `app/src-tauri/src/lib.rs` (imports line 2, `build_tray_menu` lines 145-156, `refresh_tray` lines 158-168, `on_menu_event` lines 283-293)
- Modify: `app/src-tauri/src/settings_window.rs` (`persist` line 231, `set_setting` lines 370-385)
- Modify: `app/src/settings.ts` (listeners near line 141)

**Interfaces:**
- Consumes: Task 1's DOM only via the existing generic `reflect()`; `AppState.update: Mutex<Option<UpdateInfo>>` (UpdateInfo is `Clone`); `AppState.tray`.
- Produces: tray menu id `"game_mode"` (CheckMenuItem); event `ma://settings-changed` (payload: the new bool, listeners may ignore it); `settings_window::persist` becomes `pub(crate)`.

- [ ] **Step 1: Update tray_labels tests to expect the new entry**

In `app/src-tauri/src/updater.rs`, update the assertions in `tray_labels_inserts_update_above_quit` (lines 211 and 215):

```rust
        assert_eq!(plain.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "ai", "game_mode", "quit"]);
```

```rust
        assert_eq!(with.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "ai", "game_mode", "update", "quit"]);
        assert_eq!(with[4].1, "Install update (v0.2.0)");
```

(Note the index change `with[3]` → `with[4]` for the update label.)

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p app tray_labels`
Expected: FAIL — actual id list has no `game_mode`.

- [ ] **Step 3: Add the entry to tray_labels**

In `updater.rs` `tray_labels` (line 46), the current body builds `v` with test/test_palette/ai then appends update/quit. Add after the `("ai", ...)` element of the initial `vec![`:

```rust
        ("game_mode", "Game mode".to_string()),
```

- [ ] **Step 4: Verify tray_labels tests pass**

Run: `cargo test -p app tray_labels`
Expected: PASS.

- [ ] **Step 5: Render game_mode as a CheckMenuItem in build_tray_menu**

In `app/src-tauri/src/lib.rs`, change the menu import (line 2):

```rust
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
```

Replace `build_tray_menu` (lines 145-156) with:

```rust
fn build_tray_menu(
    app: &tauri::AppHandle,
    update: Option<&updater::UpdateInfo>,
) -> tauri::Result<Menu<tauri::Wry>> {
    // Checked state read at build time; every game_mode change rebuilds the menu.
    let game_mode = app.state::<AppState>().config.lock().unwrap().game_mode;
    let mut items: Vec<Box<dyn tauri::menu::IsMenuItem<tauri::Wry>>> = Vec::new();
    for (id, label) in updater::tray_labels(update) {
        if id == "game_mode" {
            items.push(Box::new(CheckMenuItem::with_id(app, id, label, true, game_mode, None::<&str>)?));
        } else {
            items.push(Box::new(MenuItem::with_id(app, id, label, true, None::<&str>)?));
        }
    }
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = items.iter().map(|i| i.as_ref()).collect();
    Menu::with_items(app, &refs)
}
```

Also remove the now-stale attribute on `refresh_tray` (line 159) — it's used unconditionally from Step 7 on:

```rust
/// Rebuild the tray menu to reflect the current update and game-mode state (no-op if the
/// tray isn't stored yet).
pub(crate) fn refresh_tray(app: &tauri::AppHandle, update: Option<&updater::UpdateInfo>) {
```

(Keep the function body unchanged.)

- [ ] **Step 6: Handle the tray click — flip, persist, rebuild, notify**

In `settings_window.rs`, make `persist` crate-visible (line 231):

```rust
pub(crate) fn persist(cfg: &classify::Config) {
```

In `lib.rs` `on_menu_event` (lines 283-293), add an arm before `"quit"`:

```rust
                    "game_mode" => {
                        let on = {
                            let state = app.state::<AppState>();
                            let mut cfg = state.config.lock().unwrap();
                            cfg.game_mode = !cfg.game_mode;
                            settings_window::persist(&cfg);
                            cfg.game_mode
                        };
                        let update = app.state::<AppState>().update.lock().unwrap().clone();
                        refresh_tray(app, update.as_ref());
                        // Panel webview persists across shows — tell it to re-read settings.
                        let _ = app.emit("ma://settings-changed", on);
                    }
```

(`AppState` is `settings_window::AppState`, already imported in lib.rs; `app.emit` needs `tauri::Emitter`, already in scope — it's used at line 289.)

- [ ] **Step 7: Sync panel → tray in set_setting**

In `settings_window.rs` `set_setting` (after the `box_win` emit block, before the closing brace, line 384):

```rust
    // A panel game-mode flip must be mirrored by the tray menu's checkmark.
    if key == "game_mode" {
        let update = state.update.lock().unwrap().clone();
        crate::refresh_tray(&app, update.as_ref());
    }
```

- [ ] **Step 8: Panel listens for tray-originated changes**

In `app/src/settings.ts`, next to the existing listeners (after line 143's `ma://update-progress` block):

```typescript
listen("ma://settings-changed", () => {
  invoke<Settings>("get_settings").then(reflect).catch(() => {});
});
```

(`listen` and `invoke` are already imported in this file.)

- [ ] **Step 9: Run the full suites**

Run: `cargo test` (repo root), then `cd app && npx vitest run && npx tsc --noEmit`
Expected: all pass. The Rust glue (menu build, event arm) has no unit-test surface — it's `#[cfg(windows)]`-style Tauri wiring verified in Task 3.

- [ ] **Step 10: Commit**

```bash
git add app/src-tauri/src/updater.rs app/src-tauri/src/lib.rs app/src-tauri/src/settings_window.rs app/src/settings.ts
git commit -m "feat(tray): Game mode check item synced two-way with the panel"
```

---

### Task 3: Rebuild the daemon and verify live

**Files:** none (build + manual verification).

- [ ] **Step 1: Stop the daemon and rebuild with the Tauri CLI**

```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
```

Expected: `Finished 'release' profile` and `Built application at: ...\target\release\app.exe`. (Plain cargo would produce a dev-mode binary with a blank panel — never use it here.)

- [ ] **Step 2: Relaunch**

```powershell
Start-Process "target\release\app.exe" -WorkingDirectory "C:\Users\sager\Git Repos\Mouse Alerts"
```

- [ ] **Step 3: Manual verification checklist (user-assisted)**

1. Open the tray panel: Game mode row sits in the command center under "Hide in VS Code"; the Media drawer no longer lists it; the taller command center is not clipped by the panel window (if it is, bump the settings window height in `settings_window.rs`).
2. Toggle Game mode ON in the panel → Media drawer's pause/exit-fullscreen rows grey out; right-click the tray icon → "Game mode" shows a checkmark.
3. With the panel still open, click the tray "Game mode" item → checkmark clears AND the panel toggle flips off live (the `ma://settings-changed` path).
4. Regression: with Game mode ON, `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "test"` then MB5 → palette is rules-only; flip Game mode OFF, MB5 again → AI section pops in (the on-demand retry).
5. Confirm `%APPDATA%\mouse-alerts\config.toml` ends with the state you left the toggle in.

- [ ] **Step 4: Final state check**

Run: `git status --short` — only intended files; `git log --oneline -3` shows the two feature commits on `feat/game-mode-surfacing`.
