//! Tray-anchored settings panel: positioning + show/hide/toggle.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use serde_json::{json, Value};
use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition};

/// Fixed panel width (CSS px), in sync with the settings window in tauri.conf.json.
const PANEL_W: f64 = 380.0;

/// When the panel was last hidden by losing focus. Used to defeat the tray-click race:
/// clicking the tray while the panel is open first deactivates it (Windows fires
/// `Focused(false)` → `hide()` on mouse-down), and only then does the tray `Click`/`Up`
/// event arrive — without this guard, `toggle_settings` would see a hidden window and
/// immediately reopen it, so the tray could never close the panel.
static LAST_HIDE: Mutex<Option<Instant>> = Mutex::new(None);
const REOPEN_GUARD: Duration = Duration::from_millis(250);

/// Record that the panel was just hidden (call from the focus-loss handler).
pub fn mark_hidden() {
    *LAST_HIDE.lock().unwrap() = Some(Instant::now());
}

fn hidden_recently() -> bool {
    LAST_HIDE
        .lock()
        .unwrap()
        .map_or(false, |t| t.elapsed() < REOPEN_GUARD)
}

/// Live, app-wide settings. `config` mirrors the persisted Config (the panel-editable subset
/// is what matters here); `paused` is runtime-only (a global mute, reset on restart).
pub struct AppState {
    pub config: Mutex<classify::Config>,
    pub paused: AtomicBool,
}

/// Whether a request should defer (Ask) without showing a box.
pub fn should_defer(paused: bool) -> bool { paused }

/// When set, the NEXT box is placed at screen center instead of under the cursor. Used by the
/// "Test box" preview (the cursor is usually on the tray/settings panel, which would cover it).
static CENTER_NEXT: AtomicBool = AtomicBool::new(false);
pub fn request_centered_box() { CENTER_NEXT.store(true, Ordering::Relaxed); }
pub fn take_centered_box() -> bool { CENTER_NEXT.swap(false, Ordering::Relaxed) }

/// Whether to play the alert chime. `at_terminal` = the user is focused on this project's
/// VS Code/terminal (so they already see the request and don't need a sound).
pub fn should_play_sound(sound_enabled: bool, only_when_away: bool, at_terminal: bool) -> bool {
    sound_enabled && (!only_when_away || !at_terminal)
}

#[tauri::command]
pub fn get_theme(state: tauri::State<AppState>) -> String {
    state.config.lock().unwrap().theme.clone()
}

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

/// Resize the panel window to the content height the frontend measured (CSS px), capped to the
/// work area, and re-anchor bottom-right so it grows UPWARD from the tray (the bottom stays put).
#[tauri::command]
pub fn resize_settings(app: tauri::AppHandle, height: f64) {
    if let Some(win) = app.get_webview_window("settings") {
        let work = cursor_work_area(&app);
        let max_h = ((work.3 - work.1) as f64 - 24.0).max(200.0);
        let h = height.min(max_h).max(160.0);
        let _ = win.set_size(LogicalSize::new(PANEL_W, h));
        if let Ok(size) = win.outer_size() {
            let (x, y) = anchor_top_left(work, (size.width, size.height), 12);
            let _ = win.set_position(PhysicalPosition::new(x, y));
        }
    }
}

pub fn toggle_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        if win.is_visible().unwrap_or(false) {
            mark_hidden();
            let _ = win.hide();
        } else if !hidden_recently() {
            // Skip the reopen if a focus-loss hide just fired (the tray click that's
            // closing the panel); a genuine open-from-closed has no recent hide.
            show_settings(app);
        }
    }
}

/// Apply one key/value to the config; returns false for unknown keys.
pub fn apply_setting(cfg: &mut classify::Config, key: &str, value: &Value) -> bool {
    match key {
        "theme"               => { if let Some(s) = value.as_str()  { cfg.theme = s.to_string(); } }
        "suppress_in_vscode"  => { if let Some(b) = value.as_bool() { cfg.suppress_in_vscode = b; } }
        "reduce_motion"       => { if let Some(b) = value.as_bool() { cfg.reduce_motion = b; } }
        "text_scale"          => { if let Some(n) = value.as_f64()  { cfg.text_scale = n; } }
        "sound_enabled"       => { if let Some(b) = value.as_bool() { cfg.sound_enabled = b; } }
        "sound_only_when_away"=> { if let Some(b) = value.as_bool() { cfg.sound_only_when_away = b; } }
        // "launch_at_login" is intentionally NOT handled here: it must go through
        // set_launch_at_login, which also toggles the OS autostart. Routing it through the
        // generic set_setting would persist the flag while leaving autostart out of sync.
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
    let mut cfg = state.config.lock().unwrap();
    cfg.launch_at_login = on;
    persist(&cfg);
}

#[tauri::command]
pub fn open_config() {
    if let Some(dir) = dirs::config_dir() {
        let path = dir.join("mouse-alerts").join("config.toml");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if !path.exists() {
            let _ = std::fs::write(&path, classify::Config::default().to_toml().unwrap_or_default());
        }
        let _ = open::that(path);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_gating() {
        assert!(!should_play_sound(false, false, false)); // disabled
        assert!(should_play_sound(true, false, true));     // enabled, not away-gated
        assert!(!should_play_sound(true, true, true));     // away-only, but at terminal
        assert!(should_play_sound(true, true, false));     // away-only, and away
    }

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

    #[test]
    fn paused_defers() {
        assert!(should_defer(true));
        assert!(!should_defer(false));
    }

    #[test]
    fn mark_hidden_makes_a_reopen_recent() {
        // After a focus-loss hide, the tray-click reopen guard should consider it recent.
        mark_hidden();
        assert!(hidden_recently());
    }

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
