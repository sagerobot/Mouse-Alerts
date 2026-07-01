# In-App Updates Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let shared installs of the Mouse Alerts daemon discover and one-click-install new versions from GitHub Releases, without disturbing the author's repo-based dev/dogfood workflow.

**Architecture:** Tauri v2's `tauri-plugin-updater`, driven **entirely from Rust** (no JS plugin, so no capability changes), reading a signed `latest.json` from GitHub Releases. A compile-time Cargo feature `updater` (off by default) splits the dev build (updater not compiled in) from the shared/release build (`--features updater`). An "Updates" panel drawer and a tray menu item surface an available update; install prompts before restarting.

**Tech Stack:** Rust (Tauri v2, `tauri-plugin-updater`), vanilla TypeScript + Vitest (frontend), NSIS installer + minisign-style updater signatures.

## Global Constraints

- **Windows-only.** Default shell is PowerShell 5.1 — keep any `.ps1` **ASCII-only** (no em-dashes/smart quotes).
- **Never run the app from `cargo build`** — the daily daemon and the *shared* release are built with the Tauri CLI (`npx tauri build`). `cargo build`/`cargo test` are fine for **compile-checks and unit tests only**; do not launch that binary as the daemon (it loads the dev server and shows a blank page).
- **Stop the running daemon before any Tauri build** (`Get-Process app | Stop-Process -Force`) — it locks `target/release/app.exe`.
- **Dev vs release build commands:** dev/dogfood = `cd app && npx tauri build --no-bundle` (feature off). Shared release = `cd app && npx tauri build --features updater` (feature on, requires the signing-key env var).
- **windows** crate pinned to `0.58`; **tauri** `2`.
- **Config casing:** snake_case in Rust/`config.toml`; camelCase in JSON returned to the frontend. Events are `ma://…`.
- **Signing key custody:** the updater private key is generated once, kept **outside the repo**, and backed up. It is never committed.

---

## File Structure

- `app/src-tauri/src/updater.rs` *(new)* — update types, pure helpers (unit-tested), the Tauri commands, and the feature-gated plugin glue. One responsibility: everything about updates.
- `app/src-tauri/src/lib.rs` *(modify)* — declare `mod updater`; register the plugin (gated); refactor tray-menu construction into `build_tray_menu` + `refresh_tray`; store the `TrayIcon` in state; spawn the startup check (gated); wire the `update` menu event and the new commands.
- `app/src-tauri/src/settings_window.rs` *(modify)* — add `update`, `update_checked`, `tray` fields to `AppState`.
- `app/src-tauri/Cargo.toml` *(modify)* — `updater` feature + optional `tauri-plugin-updater` dep.
- `app/src-tauri/tauri.conf.json` *(modify)* — `plugins.updater` (endpoints + pubkey) and `bundle.createUpdaterArtifacts`.
- `app/src/updates-ui.ts` *(new)* — pure builder + label for the Updates section (unit-tested).
- `app/src/updates-ui.test.ts` *(new)* — Vitest for the above.
- `app/src/settings-ui.ts` *(modify)* — add the "Updates" drawer with a mount point.
- `app/src/settings.ts` *(modify)* — load status, render the section, wire buttons + events.
- `docs/RELEASING.md` *(new)*, `README.md` / `docs/INSTALL.md` / `CLAUDE.md` *(modify)* — release runbook + updating notes.

---

## Task 1: Update types + pure helpers (`updater.rs`)

**Files:**
- Create: `app/src-tauri/src/updater.rs`
- Modify: `app/src-tauri/src/lib.rs` (add `mod updater;` near the other `mod` lines, ~line 6-10)
- Test: inline `#[cfg(test)]` module in `app/src-tauri/src/updater.rs`

**Interfaces:**
- Produces:
  - `pub struct UpdateInfo { pub version: String, pub notes: String }` (derives `Clone, serde::Serialize`)
  - `pub fn is_newer(current: &str, candidate: &str) -> bool`
  - `pub fn tray_labels(update: Option<&UpdateInfo>) -> Vec<(&'static str, String)>`
  - `pub fn update_status_json(enabled: bool, current: &str, checked: bool, info: Option<&UpdateInfo>) -> serde_json::Value`

- [ ] **Step 1: Create `updater.rs` with types, helpers, and failing tests**

```rust
//! In-app updates: types, pure helpers, Tauri commands, and (feature-gated) plugin glue.
//! The daemon drives `tauri-plugin-updater` from Rust, so no JS-side updater permission is
//! needed. Everything that actually talks to the plugin is behind `#[cfg(feature = "updater")]`;
//! the pure helpers and command shells always compile so the frontend has a stable surface.

use serde_json::{json, Value};

/// A newer release the updater found. `notes` is the release body (may be empty).
#[derive(Clone, serde::Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
}

/// Numeric dotted-version comparison: is `candidate` strictly newer than `current`?
/// Tolerant of a leading `v` and of trailing non-digits in a segment (treated as that
/// segment's leading number, else 0). Missing trailing segments count as 0.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    let a = version_parts(current);
    let b = version_parts(candidate);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if y != x {
            return y > x;
        }
    }
    false
}

fn version_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

/// The ordered tray-menu items (id, label). When an update is available an extra
/// "Install update" item is inserted just above Quit.
pub fn tray_labels(update: Option<&UpdateInfo>) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("test", "Test box".to_string()),
        ("test_palette", "Test palette".to_string()),
    ];
    if let Some(info) = update {
        v.push(("update", format!("Install update (v{})", info.version)));
    }
    v.push(("quit", "Quit".to_string()));
    v
}

/// The status object the frontend reads. `state` is derived so the panel needs no logic:
/// `disabled` (feature off) | `available` | `uptodate` (checked, none) | `idle` (not checked).
pub fn update_status_json(enabled: bool, current: &str, checked: bool, info: Option<&UpdateInfo>) -> Value {
    let state = if !enabled {
        "disabled"
    } else if info.is_some() {
        "available"
    } else if checked {
        "uptodate"
    } else {
        "idle"
    };
    json!({
        "enabled": enabled,
        "currentVersion": current,
        "state": state,
        "version": info.map(|i| i.version.clone()),
        "notes": info.map(|i| i.notes.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_newer_compares_numerically() {
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("v0.1.0", "v0.10.0")); // 10 > 1, not string order
        assert!(!is_newer("0.2.0", "0.1.0"));
        assert!(!is_newer("1.0.0", "1.0.0")); // equal is not newer
        assert!(!is_newer("1.0.0", "1.0")); // missing segment = 0
        assert!(is_newer("garbage", "0.0.1")); // malformed current -> [0]
    }

    #[test]
    fn tray_labels_inserts_update_above_quit() {
        let plain = tray_labels(None);
        assert_eq!(plain.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "quit"]);

        let info = UpdateInfo { version: "0.2.0".into(), notes: String::new() };
        let with = tray_labels(Some(&info));
        assert_eq!(with.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "update", "quit"]);
        assert_eq!(with[2].1, "Install update (v0.2.0)");
    }

    #[test]
    fn status_json_derives_state() {
        assert_eq!(update_status_json(false, "0.1.0", false, None)["state"], "disabled");
        assert_eq!(update_status_json(true, "0.1.0", false, None)["state"], "idle");
        assert_eq!(update_status_json(true, "0.1.0", true, None)["state"], "uptodate");
        let info = UpdateInfo { version: "0.2.0".into(), notes: "fixes".into() };
        let v = update_status_json(true, "0.1.0", true, Some(&info));
        assert_eq!(v["state"], "available");
        assert_eq!(v["version"], "0.2.0");
        assert_eq!(v["notes"], "fixes");
        assert_eq!(v["currentVersion"], "0.1.0");
        // absent info -> null, not missing
        assert!(update_status_json(true, "0.1.0", true, None)["version"].is_null());
    }
}
```

- [ ] **Step 2: Declare the module in `lib.rs`**

In `app/src-tauri/src/lib.rs`, add `mod updater;` alongside the existing module declarations (currently lines ~6-10: `mod mouse_hook;`, `mod palette;`, `mod peacock;`, `mod presenter;`, `mod settings_window;`):

```rust
mod mouse_hook;
mod palette;
mod peacock;
mod presenter;
mod settings_window;
mod updater;
```

- [ ] **Step 3: Run the tests to verify they pass**

Run: `cargo test -p app updater::`
Expected: PASS (3 tests: `is_newer_compares_numerically`, `tray_labels_inserts_update_above_quit`, `status_json_derives_state`).

If it fails to compile because `updater` is unused elsewhere yet, that's fine — the tests still build and run since the module is declared.

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/src/updater.rs app/src-tauri/src/lib.rs
git commit -m "feat(updater): update types + pure helpers with tests"
```

---

## Task 2: Cargo feature, plugin dependency, and Tauri config

**Files:**
- Modify: `app/src-tauri/Cargo.toml`
- Modify: `app/src-tauri/tauri.conf.json`
- Modify: `app/src-tauri/src/lib.rs` (register the plugin, gated)

**Interfaces:**
- Produces: an `updater` Cargo feature (off by default) that pulls in `tauri-plugin-updater` and, when enabled, initializes the plugin at startup. `cfg!(feature = "updater")` becomes readable everywhere.

- [ ] **Step 1: Add the feature and optional dependency to `Cargo.toml`**

In `app/src-tauri/Cargo.toml`, add a `[features]` section after `[package]` (before `[lib]`), and the optional dep in `[dependencies]`:

```toml
[features]
# Off by default so the repo/dogfood build never compiles or runs the updater.
# The shared release build enables it: `npx tauri build --features updater`.
updater = ["dep:tauri-plugin-updater"]
```

Add to `[dependencies]` (after `open = "5"`):

```toml
tauri-plugin-updater = { version = "2", optional = true }
```

- [ ] **Step 2: Register the plugin in `lib.rs`, gated**

In `app/src-tauri/src/lib.rs`, the builder currently starts as one fluent chain at `tauri::Builder::default().plugin(tauri_plugin_autostart::init(...))...`. Restructure the start so the updater plugin can be added conditionally via a shadowed `let`:

```rust
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None::<Vec<&str>>,
        ));

    #[cfg(feature = "updater")]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    builder
        .manage(Pending::default())
        .invoke_handler(tauri::generate_handler![
            // ... existing handlers unchanged ...
        ])
        // ... rest unchanged (.setup(...).run(...)) ...
```

(Only the first few lines change — everything from `.manage(Pending::default())` onward stays as it is today, just re-indented under `builder`.)

- [ ] **Step 3: Add updater config to `tauri.conf.json`**

In `app/src-tauri/tauri.conf.json`, add a `plugins` block (sibling of `app`/`bundle`) and set `createUpdaterArtifacts` inside `bundle`. Use a placeholder pubkey for now — the real one is pasted during release setup (Task 7 / RELEASING).

Add `"createUpdaterArtifacts": true` to the `bundle` object:

```json
  "bundle": {
    "active": true,
    "createUpdaterArtifacts": true,
    "targets": "all",
    "icon": [ ... unchanged ... ]
  },
```

Add a top-level `plugins` block (after the `bundle` block):

```json
  "plugins": {
    "updater": {
      "endpoints": [
        "https://github.com/sagerobot/Mouse-Alerts/releases/latest/download/latest.json"
      ],
      "pubkey": "REPLACE_WITH_TAURI_SIGNER_PUBLIC_KEY"
    }
  }
```

> Note: `createUpdaterArtifacts: true` means any **bundling** build (i.e. without `--no-bundle`) will require the signing key env var `TAURI_SIGNING_PRIVATE_KEY`. The dev build uses `--no-bundle`, so it is unaffected. This is documented in RELEASING.md (Task 7).

- [ ] **Step 4: Verify both feature states compile**

Run: `cargo build -p app`
Expected: compiles (updater plugin NOT included).

Run: `cargo build -p app --features updater`
Expected: compiles (updater plugin included; first build downloads the crate).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/Cargo.toml app/src-tauri/tauri.conf.json app/src-tauri/src/lib.rs app/Cargo.lock
git commit -m "feat(updater): add off-by-default updater feature, dep, and config"
```

---

## Task 3: State fields, status command, and tray-menu refactor

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (AppState fields)
- Modify: `app/src-tauri/src/lib.rs` (`build_tray_menu`, `refresh_tray`, store tray, register `get_update_status`)
- Modify: `app/src-tauri/src/updater.rs` (`status_value`, `get_update_status` command)

**Interfaces:**
- Consumes: `UpdateInfo`, `update_status_json`, `tray_labels` (Task 1).
- Produces:
  - `AppState.update: Mutex<Option<UpdateInfo>>`, `AppState.update_checked: AtomicBool`, `AppState.tray: Mutex<Option<tauri::tray::TrayIcon>>`
  - `updater::status_value(app: &tauri::AppHandle) -> serde_json::Value`
  - `#[tauri::command] updater::get_update_status(app) -> serde_json::Value`
  - `crate::build_tray_menu(app, Option<&UpdateInfo>) -> tauri::Result<Menu<Wry>>`, `crate::refresh_tray(app, Option<&UpdateInfo>)`

- [ ] **Step 1: Add the new `AppState` fields**

In `app/src-tauri/src/settings_window.rs`, add three fields to the `AppState` struct (after `reply_hwnd`):

```rust
    /// Latest update found by a check (display info only). None = up to date / not yet checked.
    pub update: Mutex<Option<crate::updater::UpdateInfo>>,
    /// Whether an update check has completed at least once this run.
    pub update_checked: AtomicBool,
    /// The tray icon handle, so its menu can be rebuilt when an update appears.
    pub tray: Mutex<Option<tauri::tray::TrayIcon>>,
```

- [ ] **Step 2: Add `status_value` + `get_update_status` to `updater.rs`**

Append to `app/src-tauri/src/updater.rs` (before the `#[cfg(test)]` module):

```rust
use std::sync::atomic::Ordering;
use tauri::Manager;

use crate::settings_window::AppState;

/// Build the current status object from live `AppState`. Feature-independent.
pub fn status_value(app: &tauri::AppHandle) -> Value {
    let enabled = cfg!(feature = "updater");
    let state = app.state::<AppState>();
    let checked = state.update_checked.load(Ordering::Relaxed);
    let info = state.update.lock().unwrap();
    update_status_json(enabled, env!("CARGO_PKG_VERSION"), checked, info.as_ref())
}

#[tauri::command]
pub fn get_update_status(app: tauri::AppHandle) -> Value {
    status_value(&app)
}
```

- [ ] **Step 3: Refactor tray-menu construction in `lib.rs`**

In `app/src-tauri/src/lib.rs`, add these two functions (top-level, e.g. after `center_box_on_screen`). Add `use settings_window::AppState;` near the top imports (`Manager` is already imported):

```rust
/// Build the tray menu from `updater::tray_labels`, so the "Install update" item is added
/// exactly when an update is available. Used for both the initial menu and later rebuilds.
fn build_tray_menu(
    app: &tauri::AppHandle,
    update: Option<&updater::UpdateInfo>,
) -> tauri::Result<Menu<tauri::Wry>> {
    let items: Vec<MenuItem<tauri::Wry>> = updater::tray_labels(update)
        .into_iter()
        .map(|(id, label)| MenuItem::with_id(app, id, label, true, None::<&str>))
        .collect::<tauri::Result<_>>()?;
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> =
        items.iter().map(|i| i as &dyn tauri::menu::IsMenuItem<tauri::Wry>).collect();
    Menu::with_items(app, &refs)
}

/// Rebuild the tray menu to reflect the current update state (no-op if the tray isn't stored yet).
pub(crate) fn refresh_tray(app: &tauri::AppHandle, update: Option<&updater::UpdateInfo>) {
    if let Ok(menu) = build_tray_menu(app, update) {
        let state = app.state::<AppState>();
        if let Some(tray) = state.tray.lock().unwrap().as_ref() {
            let _ = tray.set_menu(Some(menu));
        }
    }
}
```

Update the `use` line for menu types at the top of `lib.rs` to include `MenuItem` (already present) — confirm it reads:

```rust
use tauri::menu::{Menu, MenuItem};
```

- [ ] **Step 4: Use `build_tray_menu` in `setup` and store the tray handle**

In `setup`, replace the manual menu construction (the `test_item`/`palette_item`/`quit_item`/`Menu::with_items` block) with:

```rust
            let menu = build_tray_menu(app.handle(), None)?;
```

Then capture the built tray icon into a variable so it can be stored in state:

```rust
            let tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Mouse Alerts")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, button_state: tauri::tray::MouseButtonState::Up, .. } = event {
                        settings_window::toggle_settings(tray.app_handle());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "test" => show_test_box(app),
                    "test_palette" => palette::trigger_palette(app.clone()),
                    "update" => {
                        settings_window::show_settings(app);
                        let _ = app.emit("ma://focus-updates", ());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
```

In the `app.manage(settings_window::AppState { ... })` literal (currently ~line 253), add the three new fields:

```rust
                update: std::sync::Mutex::new(None),
                update_checked: std::sync::atomic::AtomicBool::new(false),
                tray: std::sync::Mutex::new(Some(tray)),
```

- [ ] **Step 5: Register `get_update_status`**

Add `updater::get_update_status,` to the `tauri::generate_handler![ ... ]` list in `run()`.

- [ ] **Step 6: Verify it compiles (both feature states)**

Run: `cargo build -p app`
Expected: compiles.

Run: `cargo build -p app --features updater`
Expected: compiles.

- [ ] **Step 7: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs app/src-tauri/src/updater.rs
git commit -m "feat(updater): state fields, get_update_status, tray-menu refactor"
```

---

## Task 4: Feature-gated check / install / restart glue

**Files:**
- Modify: `app/src-tauri/src/updater.rs` (gated functions + three commands)
- Modify: `app/src-tauri/src/lib.rs` (spawn startup check; register commands)

**Interfaces:**
- Consumes: `status_value`, `refresh_tray`, `is_newer`, `AppState`.
- Produces:
  - `#[tauri::command] async updater::check_for_update(app) -> serde_json::Value`
  - `#[tauri::command] async updater::install_update(app) -> Result<(), String>`
  - `#[tauri::command] updater::restart_app(app)`
  - `#[cfg(feature="updater")] pub async updater::run_check_and_store(app: &tauri::AppHandle)`

- [ ] **Step 1: Add the commands and gated glue to `updater.rs`**

Append to `app/src-tauri/src/updater.rs` (before the `#[cfg(test)]` module). Note the emit import:

```rust
use tauri::Emitter;

/// Manual re-check (panel "Check now"). Runs a check, stores the result, refreshes the tray,
/// and returns the fresh status for the frontend to render.
#[tauri::command]
pub async fn check_for_update(app: tauri::AppHandle) -> Value {
    #[cfg(feature = "updater")]
    run_check_and_store(&app).await;
    status_value(&app)
}

/// Download + install the pending update, emitting `ma://update-progress` (0..100). On success
/// the frontend shows "restart now?"; nothing restarts here.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(feature = "updater")]
    {
        return install_impl(app).await;
    }
    #[cfg(not(feature = "updater"))]
    {
        let _ = app;
        Err("Updater is not enabled in this build".to_string())
    }
}

/// Relaunch the daemon onto the freshly installed version. Called only after the user confirms.
#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
}

#[cfg(feature = "updater")]
async fn do_check(app: &tauri::AppHandle) -> Option<UpdateInfo> {
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().ok()?;
    match updater.check().await {
        Ok(Some(update)) => Some(UpdateInfo {
            version: update.version.clone(),
            notes: update.body.clone().unwrap_or_default(),
        }),
        _ => None,
    }
}

/// Run a check, store the result in `AppState`, refresh the tray, and notify the panel.
#[cfg(feature = "updater")]
pub async fn run_check_and_store(app: &tauri::AppHandle) {
    let found = do_check(app).await
        .filter(|info| is_newer(env!("CARGO_PKG_VERSION"), &info.version));
    let state = app.state::<AppState>();
    state.update_checked.store(true, Ordering::Relaxed);
    *state.update.lock().unwrap() = found.clone();
    crate::refresh_tray(app, found.as_ref());
    if let Some(info) = found {
        let _ = app.emit("ma://update-available", info);
    }
}

#[cfg(feature = "updater")]
async fn install_impl(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update available".to_string())?;

    let mut downloaded: usize = 0;
    let app_for_progress = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                downloaded += chunk;
                let pct = total
                    .map(|t| ((downloaded as f64 / t as f64) * 100.0).min(100.0) as u32)
                    .unwrap_or(0);
                let _ = app_for_progress.emit("ma://update-progress", pct);
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;

    let _ = app.emit("ma://update-progress", 100u32);
    Ok(())
}
```

- [ ] **Step 2: Spawn the startup check (gated) in `lib.rs`**

In `setup`, after `app.manage(settings_window::AppState { ... })` (so the state exists), add:

```rust
            #[cfg(feature = "updater")]
            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    updater::run_check_and_store(&h).await;
                });
            }
```

- [ ] **Step 3: Register the three commands**

Add to the `tauri::generate_handler![ ... ]` list:

```rust
            updater::check_for_update,
            updater::install_update,
            updater::restart_app,
```

- [ ] **Step 4: Verify both feature states compile**

Run: `cargo build -p app`
Expected: compiles (no-op install returns an error string; no plugin code).

Run: `cargo build -p app --features updater`
Expected: compiles (plugin glue included).

- [ ] **Step 5: Run the full Rust test suite**

Run: `cargo test`
Expected: PASS, including the Task 1 `updater::` tests.

- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/updater.rs app/src-tauri/src/lib.rs
git commit -m "feat(updater): check/install/restart commands + startup check"
```

---

## Task 5: Frontend Updates section (pure builder + tests)

**Files:**
- Create: `app/src/updates-ui.ts`
- Test: `app/src/updates-ui.test.ts`

**Interfaces:**
- Produces:
  - `export type UpdateStatus` (fields: `enabled`, `currentVersion`, `state`, `version?`, `notes?`, `progress?`)
  - `export function updateStatusText(s: UpdateStatus): string`
  - `export function buildUpdatesSection(s: UpdateStatus): HTMLElement`

- [ ] **Step 1: Write the failing tests**

Create `app/src/updates-ui.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { buildUpdatesSection, updateStatusText, type UpdateStatus } from "./updates-ui";

const base: UpdateStatus = { enabled: true, currentVersion: "0.1.0", state: "idle" };

describe("updateStatusText", () => {
  it("summarizes each state", () => {
    expect(updateStatusText({ ...base, state: "disabled" })).toMatch(/dev build/i);
    expect(updateStatusText({ ...base, state: "uptodate" })).toMatch(/up to date/i);
    expect(updateStatusText({ ...base, state: "available", version: "0.2.0" })).toMatch(/0\.2\.0/);
    expect(updateStatusText({ ...base, state: "downloading", progress: 42 })).toMatch(/42/);
    expect(updateStatusText({ ...base, state: "ready" })).toMatch(/ready/i);
    expect(updateStatusText({ ...base, state: "error" })).toMatch(/error|failed/i);
  });
});

describe("buildUpdatesSection", () => {
  it("shows a muted note and no buttons on a dev build", () => {
    const el = buildUpdatesSection({ ...base, enabled: false, state: "disabled" });
    expect(el.querySelector("[data-action='update_check']")).toBeNull();
    expect(el.textContent).toMatch(/dev build/i);
  });

  it("shows Check now when enabled and up to date", () => {
    const el = buildUpdatesSection({ ...base, state: "uptodate" });
    expect(el.querySelector("[data-action='update_check']")).not.toBeNull();
    expect(el.querySelector("[data-action='update_install']")).toBeNull();
    expect(el.textContent).toContain("0.1.0"); // current version shown
  });

  it("shows Install + notes when an update is available", () => {
    const el = buildUpdatesSection({ ...base, state: "available", version: "0.2.0", notes: "Cool stuff" });
    expect(el.querySelector("[data-action='update_install']")).not.toBeNull();
    expect(el.textContent).toContain("Cool stuff");
  });

  it("shows Restart + Later when ready", () => {
    const el = buildUpdatesSection({ ...base, state: "ready" });
    expect(el.querySelector("[data-action='update_restart']")).not.toBeNull();
    expect(el.querySelector("[data-action='update_later']")).not.toBeNull();
  });
});
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd app && npx vitest run src/updates-ui.test.ts`
Expected: FAIL (cannot resolve `./updates-ui`).

- [ ] **Step 3: Implement `updates-ui.ts`**

Create `app/src/updates-ui.ts`:

```ts
// Pure builder for the "Updates" panel section. Buttons carry data-action; settings.ts binds
// them. State drives what renders; no invoke/IO here so it stays unit-testable.

export type UpdateState =
  | "disabled" | "idle" | "uptodate" | "available"
  | "checking" | "downloading" | "ready" | "error";

export type UpdateStatus = {
  enabled: boolean;
  currentVersion: string;
  state: UpdateState;
  version?: string | null;
  notes?: string | null;
  progress?: number; // 0..100 while downloading
};

export function updateStatusText(s: UpdateStatus): string {
  switch (s.state) {
    case "disabled": return "Updates are managed by your dev build.";
    case "checking": return "Checking for updates…";
    case "downloading": return `Downloading… ${Math.round(s.progress ?? 0)}%`;
    case "ready": return "Update ready — restart to finish.";
    case "available": return `Update available: v${s.version ?? "?"}`;
    case "error": return "Update check failed. Try again later.";
    case "uptodate": return "You are up to date.";
    default: return "";
  }
}

function btn(action: string, label: string): string {
  return `<button class="sp-action" data-action="${action}">${label}</button>`;
}

export function buildUpdatesSection(s: UpdateStatus): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-updates";

  const version = `<div class="sp-row"><span class="sp-row-label">Current version</span><span class="sp-updates-ver">v${s.currentVersion}</span></div>`;
  const status = `<div class="sp-updates-status">${updateStatusText(s)}</div>`;

  let controls = "";
  if (!s.enabled) {
    // dev build: status line only, no buttons
    controls = "";
  } else if (s.state === "available") {
    const notes = s.notes ? `<pre class="sp-updates-notes">${escapeHtml(s.notes)}</pre>` : "";
    controls = notes + btn("update_install", `Install v${s.version ?? ""}`) + btn("update_check", "Check again");
  } else if (s.state === "downloading" || s.state === "checking") {
    controls = ""; // in-progress: buttons hidden to prevent double-trigger
  } else if (s.state === "ready") {
    controls = btn("update_restart", "Restart now") + btn("update_later", "Later");
  } else {
    // idle / uptodate / error
    controls = btn("update_check", "Check now");
  }

  wrap.innerHTML = version + status + controls;
  return wrap;
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c] as string));
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd app && npx vitest run src/updates-ui.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src/updates-ui.ts app/src/updates-ui.test.ts
git commit -m "feat(updater): Updates panel section builder + tests"
```

---

## Task 6: Wire the Updates section into the panel

**Files:**
- Modify: `app/src/settings-ui.ts` (add the "Updates" drawer + a tip)
- Modify: `app/src/settings.ts` (load status, render, buttons, events)
- Modify: `app/src/settings.css` (minor styles for `.sp-updates*`)

**Interfaces:**
- Consumes: `buildUpdatesSection`, `UpdateStatus` (Task 5); backend commands `get_update_status`, `check_for_update`, `install_update`, `restart_app`; events `ma://update-available`, `ma://update-progress`, `ma://focus-updates`.

- [ ] **Step 1: Add the "Updates" drawer to `settings-ui.ts`**

In `app/src/settings-ui.ts`, add a tip to the `TIPS` object:

```ts
  updates: "Check for a newer version of Mouse Alerts and install it. Your app tells you when one is available.",
```

Add a drawer to the `DRAWERS` array, **before** the `General` entry:

```ts
  { name: "Updates", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Updates${info(TIPS.updates)}</span></div>` +
      `<div data-updates-mount></div>`,
  },
```

- [ ] **Step 2: Wire loading, rendering, and events in `settings.ts`**

In `app/src/settings.ts`, add imports at the top:

```ts
import { buildUpdatesSection, type UpdateStatus } from "./updates-ui";
import { listen } from "@tauri-apps/api/event";
```

After the quick-reply setup block (near the `refreshStatus` section), add the updates wiring:

```ts
// ---- Updates section ----
const updMount = panel.querySelector<HTMLElement>("[data-updates-mount]")!;
let updStatus: UpdateStatus = { enabled: false, currentVersion: "0.0.0", state: "idle" };

function renderUpdates() {
  updMount.replaceChildren(buildUpdatesSection(updStatus));
}

invoke<UpdateStatus>("get_update_status").then((s) => {
  updStatus = s;
  renderUpdates();
}).catch(() => { /* leave disabled default */ });

// Backend found an update on its startup check.
listen<{ version: string; notes: string }>("ma://update-available", (e) => {
  updStatus = { ...updStatus, enabled: true, state: "available", version: e.payload.version, notes: e.payload.notes };
  renderUpdates();
});

// Download progress during install.
listen<number>("ma://update-progress", (e) => {
  updStatus = { ...updStatus, state: e.payload >= 100 ? "ready" : "downloading", progress: e.payload };
  renderUpdates();
});

// Tray "Install update" opens the panel to this drawer.
listen("ma://focus-updates", () => {
  const drawer = updMount.closest<HTMLElement>(".sp-drawer");
  if (drawer && !drawer.classList.contains("open")) drawer.classList.add("open");
  setTimeout(() => drawer?.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
});
```

In the delegated click handler (the big `panel.addEventListener("click", ...)`), extend the final `data-action` chain (where `pause`/`test`/`quit`/`open_config` are handled) with the update actions:

```ts
  else if (action === "update_check") {
    updStatus = { ...updStatus, state: "checking" };
    renderUpdates();
    try {
      updStatus = await invoke<UpdateStatus>("check_for_update");
    } catch {
      updStatus = { ...updStatus, state: "error" };
    }
    renderUpdates();
  } else if (action === "update_install") {
    updStatus = { ...updStatus, state: "downloading", progress: 0 };
    renderUpdates();
    try {
      await invoke("install_update");
      updStatus = { ...updStatus, state: "ready", progress: 100 };
    } catch {
      updStatus = { ...updStatus, state: "error" };
    }
    renderUpdates();
  } else if (action === "update_restart") {
    await invoke("restart_app");
  } else if (action === "update_later") {
    updStatus = { ...updStatus, state: "available" };
    renderUpdates();
  }
```

- [ ] **Step 3: Add minimal styles**

In `app/src/settings.css`, append:

```css
.sp-updates-status { margin: 6px 0; opacity: 0.85; font-size: 0.9em; }
.sp-updates-ver { opacity: 0.9; }
.sp-updates-notes { max-height: 120px; overflow: auto; white-space: pre-wrap; font-size: 0.8em; opacity: 0.8; margin: 4px 0; }
```

- [ ] **Step 4: Typecheck and run the frontend tests**

Run: `cd app && npx tsc --noEmit`
Expected: no errors.

Run: `cd app && npx vitest run`
Expected: PASS (all suites, including `updates-ui.test.ts`).

- [ ] **Step 5: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings.ts app/src/settings.css
git commit -m "feat(updater): wire Updates section into the settings panel"
```

---

## Task 7: Release runbook + docs

**Files:**
- Create: `docs/RELEASING.md`
- Modify: `README.md`, `docs/INSTALL.md`, `CLAUDE.md`

**Interfaces:** none (docs only). This task also defines the **manual acceptance test** for the whole feature.

- [ ] **Step 1: Write `docs/RELEASING.md`**

Create `docs/RELEASING.md` with the by-hand runbook. Include exactly:

```markdown
# Releasing Mouse Alerts

The daemon can update itself from GitHub Releases (Tauri updater plugin). This is the
by-hand process for cutting a release. Automate later if desired.

## One-time signing setup

1. Generate an updater keypair (do this once, ever):

       cd app
       npx tauri signer generate -w %USERPROFILE%\.tauri\mouse-alerts.key

2. Copy the **public key** it prints into `app/src-tauri/tauri.conf.json` ->
   `plugins.updater.pubkey` (replacing the placeholder). Commit that change.
3. Back up the **private key file** and its password OUTSIDE this repo (password
   manager). If you lose it, existing installs can no longer verify updates.
4. NEVER commit the private key.

## Cutting a release

1. Bump `version` in `app/src-tauri/tauri.conf.json` (and `app/package.json` to match).
   Commit: `chore(release): vX.Y.Z`.
2. Stop the running daemon (it locks the exe):

       Get-Process app | Stop-Process -Force

3. Set the signing key env vars for this shell (PowerShell):

       $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$env:USERPROFILE\.tauri\mouse-alerts.key"
       $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "<the password you set>"

4. Build the SHARED release (feature on, WITH bundling so it produces the installer,
   the .sig, and latest.json):

       cd app
       npx tauri build --features updater

   Artifacts land under `app/src-tauri/target/release/bundle/nsis/`:
   - `Mouse Alerts_X.Y.Z_x64-setup.exe`
   - `Mouse Alerts_X.Y.Z_x64-setup.exe.sig`
   - `latest.json`

5. Create the GitHub Release and upload the three files:

       git tag vX.Y.Z
       git push origin vX.Y.Z
       gh release create vX.Y.Z `
         "src-tauri/target/release/bundle/nsis/Mouse Alerts_X.Y.Z_x64-setup.exe" `
         "src-tauri/target/release/bundle/nsis/Mouse Alerts_X.Y.Z_x64-setup.exe.sig" `
         "src-tauri/target/release/bundle/nsis/latest.json" `
         --title "vX.Y.Z" --notes "What changed..."

   The updater endpoint resolves `releases/latest/download/latest.json`, so the newest
   release is picked up automatically.

## Verifying an update end-to-end

1. Install an OLDER shared build (e.g. vX.Y.(Z-1)) via its `-setup.exe`. This is the
   "user" copy; it lives in `%LOCALAPPDATA%`, separate from your repo build.
2. Publish vX.Y.Z as above.
3. Launch the installed copy. Within a few seconds the tray menu should gain
   "Install update (vX.Y.Z)", and the panel's Updates drawer should show it.
4. Click Install -> watch the % -> click Restart now -> the daemon relaunches on vX.Y.Z
   (confirm via the panel's Current version).

## Dev vs release builds (IMPORTANT)

- Your daily driver / dogfood build: `npx tauri build --no-bundle` (updater feature OFF,
  no bundling, no signing key needed). This build NEVER self-updates. Keep running it
  from the repo's `target/release/app.exe` as always.
- Do NOT install the shared build on your dev machine, or the installed copy and the
  repo copy will both try to own autostart and the `\\.\pipe\mouse-alerts` pipe. Test
  the installed flow in a throwaway way only.
```

- [ ] **Step 2: Add an "Updating" note to `README.md`**

In `README.md`, after the `## Install` section, add:

```markdown
## Updating

Mouse Alerts checks GitHub for new versions on startup. When one is available, the tray
menu shows **Install update (vX.Y.Z)** and the settings panel's **Updates** drawer offers
**Install** — it downloads and installs in place, then asks to restart. (Author: see
[docs/RELEASING.md](docs/RELEASING.md) for how releases are built and published.)
```

- [ ] **Step 3: Note the build split in `INSTALL.md` and `CLAUDE.md`**

In `docs/INSTALL.md`, under the daemon build steps, add a short note:

```markdown
> **Two daemon builds:** `npx tauri build --no-bundle` is the dev/daily build (no
> self-update). The *shared* build that others install is `npx tauri build --features
> updater` and is published as a signed GitHub Release — see
> [RELEASING.md](RELEASING.md).
```

In `CLAUDE.md`, under "Build / deploy", add a bullet:

```markdown
- **Release vs dev build:** the shared/installable build enabling the in-app updater is
  `cd app && npx tauri build --features updater` (needs the signing-key env vars; see
  `docs/RELEASING.md`). The everyday rebuild stays `npx tauri build --no-bundle` (feature
  off — never self-updates). The updater is driven from Rust (`app/src-tauri/src/updater.rs`),
  so no capability/permission changes are involved.
```

- [ ] **Step 4: Commit**

```bash
git add docs/RELEASING.md README.md docs/INSTALL.md CLAUDE.md
git commit -m "docs(updater): releasing runbook + updating/build-split notes"
```

---

## Task 8: Full verification pass

**Files:** none (verification only).

- [ ] **Step 1: Rust — all tests**

Run: `cargo test`
Expected: PASS (includes `updater::` unit tests).

- [ ] **Step 2: Rust — both feature states compile**

Run: `cargo build -p app` then `cargo build -p app --features updater`
Expected: both compile cleanly.

- [ ] **Step 3: Frontend — typecheck + tests**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: no type errors; all Vitest suites PASS.

- [ ] **Step 4: Manual smoke of the dev build (updater invisible)**

Stop the daemon, build the dev binary, relaunch it:

```powershell
Get-Process app | Stop-Process -Force
cd app; npx tauri build --no-bundle
Start-Process "..\target\release\app.exe"
```

Open the tray panel → the **Updates** drawer shows "Updates are managed by your dev
build" with no buttons; the tray menu has no update item. (Confirms the dev build is
inert, as designed.)

- [ ] **Step 5: Manual end-to-end of the shared build**

Follow `docs/RELEASING.md` → "Verifying an update end-to-end". This is the acceptance
gate for the feature (the plugin's real download/install/restart can't be unit-tested).

- [ ] **Step 6: Final commit (if any doc tweaks came out of verification)**

```bash
git add -A
git commit -m "chore(updater): verification pass"
```

---

## Self-Review Notes

- **Spec coverage:** distribution model / feature split (Tasks 2,4,7) · versioning + signing + 3 artifacts (Task 7) · `AppState.update`/`tray` + commands + startup check + events (Tasks 3,4) · tray item + panel section, both (Tasks 3,5,6) · prompt-then-restart install flow (Tasks 4,6) · Rust unit tests + Vitest + manual E2E (Tasks 1,5,8) · docs incl. RELEASING.md (Task 7). All spec sections map to a task.
- **Deviations from spec (intentional, simpler):** (1) the updater is driven from **Rust**, not the JS plugin, so **no `@tauri-apps/plugin-updater` dep and no capability/permission change** — this avoids a dev-build break where an `updater:default` permission would be rejected when the plugin is absent. (2) Transient `checking`/`downloading`/`ready` states live in the **frontend**; the backend reports only `disabled`/`idle`/`uptodate`/`available`. Both keep the design intact while removing moving parts.
- **Type consistency:** `UpdateInfo { version, notes }` used identically across Rust tasks; `check_for_update`/`install_update`/`restart_app`/`get_update_status` names match between `updater.rs`, the `generate_handler!` list, and `settings.ts`; event names `ma://update-available` / `ma://update-progress` / `ma://focus-updates` and action names `update_check`/`update_install`/`update_restart`/`update_later` match between emitter/handler and the frontend.
```
