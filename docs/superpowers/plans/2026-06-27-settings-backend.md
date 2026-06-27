# Settings Backend (Phase 2B-i) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the settings real: a single live, persisted settings store that the daemon reads on every alert, the Tauri commands the panel will call to read/change/persist them, a global pause, and live-apply of theme / text-scale / reduce-motion to the alert window.

**Architecture:** A shared `AppState { config: Mutex<Config>, paused: AtomicBool }` in Tauri managed state holds the live settings (loaded from `config.toml` at startup). The presenter reads theme / `suppress_in_vscode` / `paused` from it on each `present()` instead of startup-cached copies; when paused it defers without showing. `set_setting` mutates the store, persists the whole `Config` back to `config.toml`, and emits `ma://settings` to the box window, which live-applies theme (`data-theme`), text-scale (`--ma-text-scale`), and a reduce-motion class. The panel UI that drives these commands is **Phase 2B-ii**.

**Tech Stack:** Rust (Tauri 2 state/commands, `toml` serialize, autostart plugin), TypeScript + vanilla DOM, vitest + happy-dom, CSS.

## Global Constraints

- v1 persisted settings (all live on `Config`): `theme` (string, default "default"), `suppress_in_vscode` (bool, default false), `reduce_motion` (bool, default false), `text_scale` (f64, default 1.0), `sound_enabled` (bool, default true), `sound_only_when_away` (bool, default true), `launch_at_login` (bool, default true). `paused` is **runtime-only** (not persisted).
- Settings persist to `%APPDATA%\mouse-alerts\config.toml` (the existing config path). Writing serializes the whole `Config` (classification patterns included) — acceptable for v1; a future refinement can use `toml_edit` to preserve comments.
- Live-apply: changing `theme` / `text_scale` / `reduce_motion` updates a visible/next alert without a restart, via a `ma://settings` event carrying `{ theme, textScale, reduceMotion }` (camelCase).
- `text_scale` is applied as the CSS `--ma-text-scale` custom property on the alert root (already consumed by Phase 1A sizing).
- Keep all existing tests green (41 Rust + 31 frontend) and `tsc` clean. Commit after each task with its final-step message.

## File structure
- `crates/classify/src/lib.rs` — add settings fields to `Config`; derive `Serialize`; add `to_toml`.
- `app/src-tauri/src/settings_window.rs` — `AppState`; replace `ThemeName`/`get_theme` with state-backed reads; the settings commands.
- `app/src-tauri/src/presenter.rs` — read theme/suppress/paused from `AppState`; defer when paused.
- `app/src-tauri/src/lib.rs` — manage `AppState`; register the new commands.
- `app/src/main.ts` — listen for `ma://settings`, live-apply.
- `app/src/theme.css` — class-based reduce-motion (in addition to the media query).

---

## Task 1: Config settings fields + serialize + `to_toml`

**Files:** Modify `crates/classify/src/lib.rs`; Test inline.

**Interfaces:** Produces `Config` fields `reduce_motion: bool`, `text_scale: f64`, `sound_enabled: bool`, `sound_only_when_away: bool`, `launch_at_login: bool` (with serde defaults), `#[derive(Serialize)]` on `Config`, and `pub fn to_toml(&self) -> Result<String, toml::ser::Error>`.

- [ ] **Step 1: Write the failing test** — add to the `tests` module:

```rust
#[test]
fn settings_fields_default_and_round_trip() {
    let c = Config::default();
    assert_eq!(c.reduce_motion, false);
    assert_eq!(c.text_scale, 1.0);
    assert_eq!(c.sound_enabled, true);
    assert_eq!(c.sound_only_when_away, true);
    assert_eq!(c.launch_at_login, true);
    // to_toml then from_toml preserves a changed value
    let mut c2 = Config::default();
    c2.text_scale = 1.3;
    c2.theme = "glass".into();
    let s = c2.to_toml().unwrap();
    let back = Config::from_toml(&s).unwrap();
    assert_eq!(back.text_scale, 1.3);
    assert_eq!(back.theme, "glass");
}
```

- [ ] **Step 2: Run — expect FAIL** — `cargo test -p classify settings_fields_default_and_round_trip` → FAIL (no such fields / `to_toml`).

- [ ] **Step 3: Implement.** In `crates/classify/src/lib.rs`:

Change the derive on `Config` from `#[derive(Debug, Clone, Deserialize)]` to `#[derive(Debug, Clone, Deserialize, Serialize)]`, and update the `use` line to `use serde::{Deserialize, Serialize};`.

Add these fields to the `Config` struct (after `theme`):

```rust
    #[serde(default = "default_reduce_motion")]
    pub reduce_motion: bool,
    #[serde(default = "default_text_scale")]
    pub text_scale: f64,
    #[serde(default = "default_sound_enabled")]
    pub sound_enabled: bool,
    #[serde(default = "default_sound_only_when_away")]
    pub sound_only_when_away: bool,
    #[serde(default = "default_launch_at_login")]
    pub launch_at_login: bool,
```

Add the default fns (near `default_theme`):

```rust
fn default_reduce_motion() -> bool { false }
fn default_text_scale() -> f64 { 1.0 }
fn default_sound_enabled() -> bool { true }
fn default_sound_only_when_away() -> bool { true }
fn default_launch_at_login() -> bool { true }
```

Add to `impl Default for Config` (the struct literal): `reduce_motion: default_reduce_motion(), text_scale: default_text_scale(), sound_enabled: default_sound_enabled(), sound_only_when_away: default_sound_only_when_away(), launch_at_login: default_launch_at_login(),`.

Add to `impl Config` (next to `from_toml`):

```rust
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
```

- [ ] **Step 4: Run — expect PASS** — `cargo test -p classify` → all pass.

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(config): add v1 settings fields + serialize/to_toml"
```

---

## Task 2: Shared `AppState` + presenter reads live settings (+ pause defers)

**Files:** Modify `app/src-tauri/src/settings_window.rs`, `app/src-tauri/src/presenter.rs`, `app/src-tauri/src/lib.rs`. Test inline in `settings_window.rs`.

**Interfaces:** Produces `pub struct AppState { pub config: std::sync::Mutex<classify::Config>, pub paused: std::sync::atomic::AtomicBool }` and a pure `pub fn should_defer(paused: bool) -> bool` (paused → true). The presenter, in `present()`, reads `theme` + `suppress_in_vscode` + `paused` from `AppState`; if paused it returns `Decision::Ask` without emitting/showing.

- [ ] **Step 1: Write the failing test** — add to the `tests` module in `settings_window.rs`:

```rust
#[test]
fn paused_defers() {
    assert!(should_defer(true));
    assert!(!should_defer(false));
}
```

- [ ] **Step 2: Run — expect FAIL** — `cargo test -p app should_defer` → FAIL.

- [ ] **Step 3: Implement state + helper.** In `app/src-tauri/src/settings_window.rs`, add near the top:

```rust
use std::sync::atomic::{AtomicBool, Ordering};

/// Live, app-wide settings. `config` mirrors the persisted Config (the panel-editable subset
/// is what matters here); `paused` is runtime-only (a global mute, reset on restart).
pub struct AppState {
    pub config: Mutex<classify::Config>,
    pub paused: AtomicBool,
}

/// Whether a request should defer (Ask) without showing a box.
pub fn should_defer(paused: bool) -> bool { paused }
```

Remove the old `ThemeName` struct and the `get_theme` that reads it; replace `get_theme` with a state-backed version:

```rust
#[tauri::command]
pub fn get_theme(state: tauri::State<AppState>) -> String {
    state.config.lock().unwrap().theme.clone()
}
```

- [ ] **Step 4: Refactor the presenter.** In `app/src-tauri/src/presenter.rs`:
  - Change `TauriPresenter` to hold only `pub app: AppHandle` (remove `suppress_in_vscode` and `theme` fields).
  - At the start of the `present()` async block, read the live settings:

```rust
        let app = self.app.clone();
        Box::pin(async move {
            // Read live settings up front (clone out, drop the lock before any await).
            let (theme, suppress_in_vscode, paused) = {
                let st = app.state::<crate::settings_window::AppState>();
                let paused = st.paused.load(std::sync::atomic::Ordering::Relaxed);
                let cfg = st.config.lock().unwrap();
                (cfg.theme.clone(), cfg.suppress_in_vscode, paused)
            };
            if crate::settings_window::should_defer(paused) {
                return Decision::Ask; // global mute: defer without showing
            }
            // ... existing semaphore acquire, payload build (uses `theme`), etc.
```

  Keep the rest of `present()` unchanged (the payload already uses a `theme` variable; `suppress_in_vscode` is still passed to `watch_for_dismiss`). Remove the now-unused `let suppress_in_vscode = self.suppress_in_vscode;` / `let theme = self.theme.clone();` lines (they're replaced by the block above).

- [ ] **Step 5: Wire `lib.rs`.** Replace the `ThemeName` manage + `TauriPresenter { ... }` construction:

```rust
            let cfg = load_config();
            // Enable/disable autostart to match the persisted setting.
            // (autolaunch already enabled above; if cfg.launch_at_login is false, disable it.)
            if !cfg.launch_at_login {
                use tauri_plugin_autostart::ManagerExt;
                let _ = app.autolaunch().disable();
            }
            app.manage(settings_window::AppState {
                config: std::sync::Mutex::new(cfg.clone()),
                paused: std::sync::atomic::AtomicBool::new(false),
            });
            let presenter = Arc::new(TauriPresenter { app: handle });
```

(The classification `server::run(cfg, ...)` still uses its own `cfg` clone — leave that as-is.)

- [ ] **Step 6: Build + tests** — `cargo build -p app`; `cargo test` (root) → all PASS.

- [ ] **Step 7: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs
git commit -m "feat(settings): shared live AppState; presenter reads it + pause defers"
```

---

## Task 3: Settings commands (get/set/persist/pause/launch/open-config/test/quit)

**Files:** Modify `app/src-tauri/src/settings_window.rs`, `app/src-tauri/src/lib.rs`. Test inline.

**Interfaces:** Produces commands: `get_settings(state) -> serde_json::Value` (the v1 settings + `paused`), `set_setting(app, state, key: String, value: serde_json::Value)` (updates state, persists, emits `ma://settings`), `set_paused(state, paused: bool)`, `set_launch_at_login(app, state, on: bool)`, `open_config()`, `trigger_test(app)`, `quit_app(app)`. A pure helper `apply_setting(cfg: &mut Config, key: &str, value: &serde_json::Value) -> bool` (returns whether it recognized the key) is unit-tested.

- [ ] **Step 1: Write the failing test** — add to `settings_window.rs` tests:

```rust
#[test]
fn apply_setting_updates_known_keys() {
    let mut c = classify::Config::default();
    assert!(apply_setting(&mut c, "theme", &serde_json::json!("terminal")));
    assert_eq!(c.theme, "terminal");
    assert!(apply_setting(&mut c, "text_scale", &serde_json::json!(1.25)));
    assert_eq!(c.text_scale, 1.25);
    assert!(apply_setting(&mut c, "reduce_motion", &serde_json::json!(true)));
    assert!(c.reduce_motion);
    assert!(!apply_setting(&mut c, "bogus_key", &serde_json::json!(1)));
}
```

- [ ] **Step 2: Run — expect FAIL** — `cargo test -p app apply_setting` → FAIL.

- [ ] **Step 3: Implement.** In `app/src-tauri/src/settings_window.rs`:

```rust
use serde_json::{json, Value};

/// Apply one key/value to the config; returns false for unknown keys.
pub fn apply_setting(cfg: &mut classify::Config, key: &str, value: &Value) -> bool {
    match key {
        "theme" => { if let Some(s) = value.as_str() { cfg.theme = s.to_string(); } }
        "suppress_in_vscode" => { if let Some(b) = value.as_bool() { cfg.suppress_in_vscode = b; } }
        "reduce_motion" => { if let Some(b) = value.as_bool() { cfg.reduce_motion = b; } }
        "text_scale" => { if let Some(n) = value.as_f64() { cfg.text_scale = n; } }
        "sound_enabled" => { if let Some(b) = value.as_bool() { cfg.sound_enabled = b; } }
        "sound_only_when_away" => { if let Some(b) = value.as_bool() { cfg.sound_only_when_away = b; } }
        "launch_at_login" => { if let Some(b) = value.as_bool() { cfg.launch_at_login = b; } }
        _ => return false,
    }
    true
}

/// Persist the current config to %APPDATA%\mouse-alerts\config.toml (best-effort).
fn persist(cfg: &classify::Config) {
    if let Some(dir) = dirs::config_dir() {
        let dir = dir.join("mouse-alerts");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = cfg.to_toml() {
            let _ = std::fs::write(dir.join("config.toml"), s);
        }
    }
}

#[tauri::command]
pub fn get_settings(state: tauri::State<AppState>) -> Value {
    let cfg = state.config.lock().unwrap();
    json!({
        "theme": cfg.theme,
        "suppressInVscode": cfg.suppress_in_vscode,
        "reduceMotion": cfg.reduce_motion,
        "textScale": cfg.text_scale,
        "soundEnabled": cfg.sound_enabled,
        "soundOnlyWhenAway": cfg.sound_only_when_away,
        "launchAtLogin": cfg.launch_at_login,
        "paused": state.paused.load(Ordering::Relaxed),
    })
}

#[tauri::command]
pub fn set_setting(app: tauri::AppHandle, state: tauri::State<AppState>, key: String, value: Value) {
    let (theme, text_scale, reduce_motion) = {
        let mut cfg = state.config.lock().unwrap();
        if !apply_setting(&mut cfg, &key, &value) { return; }
        persist(&cfg);
        (cfg.theme.clone(), cfg.text_scale, cfg.reduce_motion)
    };
    // Live-apply to the alert window.
    if let Some(box_win) = app.get_webview_window("box") {
        let _ = box_win.emit("ma://settings", json!({
            "theme": theme, "textScale": text_scale, "reduceMotion": reduce_motion,
        }));
    }
}

#[tauri::command]
pub fn set_paused(state: tauri::State<AppState>, paused: bool) {
    state.paused.store(paused, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_launch_at_login(app: tauri::AppHandle, state: tauri::State<AppState>, on: bool) {
    use tauri_plugin_autostart::ManagerExt;
    if on { let _ = app.autolaunch().enable(); } else { let _ = app.autolaunch().disable(); }
    { let mut cfg = state.config.lock().unwrap(); cfg.launch_at_login = on; persist(&cfg); }
}

#[tauri::command]
pub fn open_config() {
    if let Some(dir) = dirs::config_dir() {
        let path = dir.join("mouse-alerts").join("config.toml");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if !path.exists() { let _ = std::fs::write(&path, classify::Config::default().to_toml().unwrap_or_default()); }
        let _ = open::that(path); // `open` crate (add to Cargo if missing)
    }
}

#[tauri::command]
pub fn trigger_test(app: tauri::AppHandle) {
    crate::show_test_box(&app);
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}
```

Note: `open::that` needs the `open` crate. Check `app/src-tauri/Cargo.toml`; if absent, add `open = "5"`. (Alternative without a new dep: launch the OS default via `std::process::Command` with `cmd /C start` on Windows — but `open` is cleaner and cross-platform.) `show_test_box` must be `pub(crate)` — change `fn show_test_box` to `pub(crate) fn show_test_box` in `lib.rs`.

- [ ] **Step 4: Register the commands.** In `app/src-tauri/src/lib.rs` `generate_handler!`, add: `settings_window::get_settings, settings_window::set_setting, settings_window::set_paused, settings_window::set_launch_at_login, settings_window::open_config, settings_window::trigger_test, settings_window::quit_app` (keep `settings_window::get_theme`).

- [ ] **Step 5: Build + tests** — `cargo build -p app`; `cargo test` (root) → all PASS.

- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs app/src-tauri/Cargo.toml
git commit -m "feat(settings): get/set/persist settings + pause/launch/open-config/test/quit commands"
```

---

## Task 4: Alert window live-applies theme / text-scale / reduce-motion

**Files:** Modify `app/src/main.ts`, `app/src/theme.css`. Test: `app/src/theme.test.ts`.

**Interfaces:** Consumes the `ma://settings` event from Task 3. The box root reflects: `data-theme`, `--ma-text-scale`, and a `data-reduce-motion="1"` attribute that disables animations.

- [ ] **Step 1: Write the failing CSS-contract test** — add to `app/src/theme.test.ts`:

```ts
describe("theme.css reduce-motion toggle", () => {
  it("disables animation when reduce-motion is set via attribute (not just the media query)", () => {
    expect(css).toMatch(/\[data-reduce-motion="1"\][^{]*\.ma-box[^{]*\{[^}]*animation:\s*none|\[data-reduce-motion="1"\]\s+\.ma-box[^{]*\{[^}]*animation/);
  });
});
```

- [ ] **Step 2: Run — expect FAIL** — `npm test -- theme`.

- [ ] **Step 3: Implement CSS.** Append to `app/src/theme.css`:

```css
/* Settings-driven reduce-motion (mirrors the prefers-reduced-motion media query). */
[data-reduce-motion="1"] .ma-box,
[data-reduce-motion="1"] .ma-box.ma-danger { animation: ma-fade 160ms ease-out both; }
[data-reduce-motion="1"] .ma-box.ma-danger::after { animation: none; }
```

- [ ] **Step 4: Live-apply in `main.ts`.** Add a helper and a listener. In `app/src/main.ts`, after the imports, add:

```ts
function applySettings(s: { theme?: string; textScale?: number; reduceMotion?: boolean }) {
  const root = document.documentElement;
  if (s.theme) root.dataset.theme = s.theme;
  if (typeof s.textScale === "number") root.style.setProperty("--ma-text-scale", String(s.textScale));
  if (s.reduceMotion) root.dataset.reduceMotion = "1"; else delete root.dataset.reduceMotion;
}
listen<{ theme?: string; textScale?: number; reduceMotion?: boolean }>("ma://settings", (e) => applySettings(e.payload));
```

Also, in the existing `ma://show` handler, the payload now also carries `textScale`/`reduceMotion` (Task: presenter includes them — see Step 5). Apply them there too: after `renderBox`, call `applySettings({ theme: e.payload.theme, textScale: (e.payload as any).textScale, reduceMotion: (e.payload as any).reduceMotion });` (replacing the bare `dataset.theme` line if present).

- [ ] **Step 5: Presenter includes textScale/reduceMotion in the payload.** In `app/src-tauri/src/presenter.rs`, extend the settings read to also pull `text_scale` + `reduce_motion`, and add to the `json!` payload: `"textScale": text_scale, "reduceMotion": reduce_motion,`. (Read them in the same lock block as theme.)

- [ ] **Step 6: Tests + build** — `npm test` (full) + `npx tsc --noEmit`; `cargo test` + `cargo build -p app`. All PASS.

- [ ] **Step 7: Commit**

```bash
git add app/src/main.ts app/src/theme.css app/src/theme.test.ts app/src-tauri/src/presenter.rs
git commit -m "feat(settings): alert window live-applies theme, text-scale, reduce-motion"
```

---

## Manual verification (after all tasks)
- [ ] Edit `%APPDATA%\mouse-alerts\config.toml`: set `text_scale = 1.3`, `reduce_motion = true`, `theme = "terminal"`; relaunch; trigger an alert → it's bigger, terminal-themed, no pulse/spin.
- [ ] (Once 2B-ii exists, the panel will drive these live; for now confirm the commands via the devtools console of the settings window: `await window.__TAURI__.core.invoke('get_settings')` returns the values; `invoke('set_setting',{key:'theme',value:'glass'})` persists to config.toml and emits `ma://settings`.)
- [ ] Set `set_paused` true via the same console → trigger a real hook → no box appears and the hook defers (Ask).

## Self-review notes (done during planning)
- **Spec coverage:** §5.3 persisted settings → Task 1; live store + presenter + pause → Task 2; commands (get/set/pause/launch/open-config/test/quit) → Task 3; live-apply theme/text-scale/reduce-motion → Task 4. The **panel UI** that calls these and **sound** are Phase 2B-ii.
- **Type consistency:** `AppState`/`should_defer`/`apply_setting`/`get_settings`/`set_setting`/`set_paused`/`set_launch_at_login`/`open_config`/`trigger_test`/`quit_app` defined in `settings_window.rs`, registered in `lib.rs`. Payload/event keys are camelCase (`textScale`, `reduceMotion`) matching the TS reads. `get_theme` migrated from `ThemeName` to `AppState` (settings.ts from 2A still calls `get_theme`, which keeps working).
- **Known caveat:** persisting rewrites the whole `config.toml` (patterns included), losing comments — fine for v1; refine with `toml_edit` later. The classification `server::run` keeps its startup `cfg` snapshot, so pattern edits still need a restart (panel doesn't edit patterns).
- **Out of scope (2B-ii):** the panel's expandable drawers + controls + theme-picker swatches bound to these commands, the command-center actions (pause/mute/test wired to `set_paused`/`set_setting`/`trigger_test`), and sound-on-alert.
```
