//! The window of the first start: the mouse, and a button for each agent.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::settings_window::{self, AppState};

const LABEL: &str = "welcome";

/// Welcome a new user, once. Whoever has set up an agent already isn't new.
pub fn greet(app: &AppHandle) {
    if app.state::<AppState>().config.lock().unwrap().welcomed {
        return;
    }
    let is_new = [
        settings_window::get_hook_status(app.state()),
        settings_window::get_omp_status(app.state()),
        settings_window::get_codex_hook_status(),
    ]
    .iter()
    .all(|status| status == "notSetUp" || status == "noHook");
    {
        let state = app.state::<AppState>();
        let mut cfg = state.config.lock().unwrap();
        cfg.welcomed = true;
        settings_window::persist(&cfg);
    }
    if is_new {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = show_welcome(app).await {
                crate::boxlog::log(&format!("welcome: {e}"));
            }
        });
    }
}

/// Async, because on Windows a window can't be made on the main thread while it handles an event.
#[tauri::command]
pub async fn show_welcome(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(LABEL) {
        return win.set_focus().map_err(|e| e.to_string());
    }
    // As tall as it likes, but a small laptop has less: its title bar and the taskbar need room as well.
    const TALL: f64 = 700.0;
    const TITLE_BAR: f64 = 40.0;
    let room = app.primary_monitor().ok().flatten().map_or(TALL, |m| m.work_area().size.height as f64 / m.scale_factor() - TITLE_BAR);
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("welcome.html".into()))
        .title("Welcome to Mouse Alerts")
        .inner_size(600.0, TALL.min(room))
        .resizable(false)
        .maximizable(false)
        .center()
        .visible(false)
        .build()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The page is drawn, so nobody sees it empty.
#[tauri::command]
pub fn welcome_ready(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
pub fn close_welcome(window: WebviewWindow) {
    let _ = window.close();
}
