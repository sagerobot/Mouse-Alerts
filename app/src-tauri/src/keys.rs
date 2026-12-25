//! Answering an alert without the mouse: a shortcut that works in any program, but only while an alert is up, so it takes
//! nothing away from other programs otherwise. It only goes to the alert. What answers it is a second press, in there.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const SETTLES: Duration = Duration::from_millis(70);

#[derive(Default)]
pub struct Keys {
    /// The shortcut that is on now.
    on: Mutex<Option<String>>,
    /// The window the user came from with it.
    from: Mutex<Option<isize>>,
}

/// An alert is on the screen.
pub fn offer(app: &AppHandle) {
    let wanted = app.state::<crate::settings_window::AppState>().config.lock().unwrap().alert_shortcut.trim().to_string();
    let keys = app.state::<Keys>();
    let mut on = keys.on.lock().unwrap();
    if on.as_deref() == Some(&wanted) {
        return;
    }
    if let Some(old) = on.take() {
        let _ = app.global_shortcut().unregister(old.as_str());
    }
    if wanted.is_empty() {
        return;
    }
    // On its release, or the page would get the rest of a long press as if it were meant for a button.
    let done = app.global_shortcut().on_shortcut(wanted.as_str(), |app, _, event| {
        if event.state() == ShortcutState::Released {
            go(app);
        }
    });
    match done {
        Ok(()) => *on = Some(wanted),
        Err(e) => crate::boxlog::log(&format!("keys: {wanted} can't be used: {e}")),
    }
}

/// Take the user to the alert.
fn go(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let Some(win) = app.get_webview_window("box").filter(|w| w.is_visible().unwrap_or(false)) else { return };
        let Ok(own) = win.hwnd().map(|h| h.0 as isize) else { return };
        let front = foreground::foreground_window_handle();
        if front != Some(own) {
            *app.state::<Keys>().from.lock().unwrap() = front;
            foreground::take_back(own);
            let _ = win.set_focus();
        }
        let _ = win.emit_to("box", "ma://keys", ());
        // The page only takes the keyboard once its window has it, which can be a moment later the first time.
        tauri::async_runtime::spawn(async move {
            for _ in 0..3 {
                if foreground::foreground_window_handle() == Some(own) {
                    let _ = win.as_ref().set_focus();
                }
                tokio::time::sleep(SETTLES).await;
            }
        });
    });
}

/// The alert is about to go: put the user back where they were, unless they have left it since.
pub fn leave(app: &AppHandle, win: &WebviewWindow) {
    let keys = app.state::<Keys>();
    if let Some(on) = keys.on.lock().unwrap().take() {
        let _ = app.global_shortcut().unregister(on.as_str());
    }
    let from = keys.from.lock().unwrap().take();
    if let (Some(from), Ok(own)) = (from, win.hwnd()) {
        if foreground::foreground_window_handle() == Some(own.0 as isize) {
            foreground::focus_window(from);
        }
    }
}
