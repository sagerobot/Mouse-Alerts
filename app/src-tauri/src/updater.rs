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
#[cfg_attr(not(feature = "updater"), allow(dead_code))]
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

#[cfg_attr(not(feature = "updater"), allow(dead_code))]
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
        ("reset_box", "Reset alert windows".to_string()),
        ("ai", "AI settings && benchmark".to_string()),
        ("game_mode", "Game mode".to_string()),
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

#[cfg(feature = "updater")]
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
        Ok(None) => None,
        Err(e) => {
            eprintln!("mouse-alerts: update check failed: {e}");
            None
        }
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
        assert_eq!(plain.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "reset_box", "ai", "game_mode", "quit"]);

        let info = UpdateInfo { version: "0.2.0".into(), notes: String::new() };
        let with = tray_labels(Some(&info));
        assert_eq!(with.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "test_palette", "reset_box", "ai", "game_mode", "update", "quit"]);
        assert_eq!(with[5].1, "Install update (v0.2.0)");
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
