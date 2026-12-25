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

/// The ordered tray-menu items (id, label). When an update is available an extra
/// "Install update" item is inserted just above Quit.
pub fn tray_labels(update: Option<&UpdateInfo>) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("test", "Test alert".to_string()),
        ("reset_box", "Reset alert window".to_string()),
        ("quiet", "Quiet for an hour".to_string()),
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
pub async fn check_for_update(app: tauri::AppHandle) -> Result<Value, String> {
    #[cfg(feature = "updater")]
    run_check_and_store(&app).await?;
    Ok(status_value(&app))
}

/// Download + install the pending update, emitting `ma://update-progress` (0..100). If that works it never
/// returns: the installer ends this program, and starts the new one. Agents in the background go on.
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

/// Look for a new version now and then, for as long as the program runs.
#[cfg(feature = "updater")]
pub async fn run(app: tauri::AppHandle) {
    const AGAIN: std::time::Duration = std::time::Duration::from_secs(12 * 60 * 60);
    /// After a check that failed: at login there is often no network yet.
    const RETRY: std::time::Duration = std::time::Duration::from_secs(15 * 60);
    loop {
        let next = match run_check_and_store(&app).await {
            Ok(()) => AGAIN,
            Err(e) => {
                crate::boxlog::log(&format!("update: check failed: {e}"));
                RETRY
            }
        };
        tokio::time::sleep(next).await;
    }
}

/// Run a check, store the result in `AppState`, refresh the tray, and notify the panel.
#[cfg(feature = "updater")]
async fn run_check_and_store(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    let found = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?
        .map(|u| UpdateInfo { version: u.version, notes: u.body.unwrap_or_default() });
    let state = app.state::<AppState>();
    state.update_checked.store(true, Ordering::Relaxed);
    *state.update.lock().unwrap() = found.clone();
    crate::refresh_tray(app, found.as_ref());
    if let Some(info) = found {
        let _ = app.emit("ma://update-available", info);
    }
    crate::dock::changed(app);
    Ok(())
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
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_labels_inserts_update_above_quit() {
        let plain = tray_labels(None);
        assert_eq!(plain.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "reset_box", "quiet", "game_mode", "quit"]);

        let info = UpdateInfo { version: "0.2.0".into(), notes: String::new() };
        let with = tray_labels(Some(&info));
        assert_eq!(with.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["test", "reset_box", "quiet", "game_mode", "update", "quit"]);
        assert_eq!(with[4].1, "Install update (v0.2.0)");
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
