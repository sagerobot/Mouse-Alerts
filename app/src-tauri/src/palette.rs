use crate::settings_window::AppState;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Whether the palette is currently shown. Drives the MB5 toggle (press again to dismiss)
/// without needing a cross-thread window query in the hook path.
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);

/// Hide the palette, mark it not-visible, and clear the captured target. Safe from any thread.
pub fn dismiss(app: &AppHandle) {
    PALETTE_VISIBLE.store(false, Ordering::Relaxed);
    *app.state::<AppState>().reply_hwnd.lock().unwrap() = None;
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.hide();
        }
    });
}

/// Trigger handler. **Toggle:** if the palette is already visible, dismiss it (MB5 press-again-to-
/// close). Otherwise compute the responses for the cached last message and, if any, show it at the
/// cursor targeting `hwnd` (the window focused when the trigger fired). No-op when empty.
///
/// The palette window is non-focusing (`"focus": false`), so VS Code stays the foreground window
/// while it's up — which is exactly why a second MB5 press still satisfies the hook's
/// VS-Code-foreground gate and reaches this toggle.
pub fn request_show(app: &AppHandle, hwnd: isize) {
    if PALETTE_VISIBLE.load(Ordering::Relaxed) {
        dismiss(app);
        return;
    }
    let (responses, theme, text_scale) = {
        let st = app.state::<AppState>();
        let last = st.last_message.lock().unwrap().clone();
        let cfg = st.config.lock().unwrap();
        (
            classify::resolve_quick_replies(&last, &cfg.quick_reply),
            cfg.theme.clone(),
            cfg.text_scale,
        )
    };
    if responses.is_empty() {
        return;
    }
    *app.state::<AppState>().reply_hwnd.lock().unwrap() = Some(hwnd);
    PALETTE_VISIBLE.store(true, Ordering::Relaxed);
    let payload = json!({ "responses": responses, "theme": theme, "textScale": text_scale });
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.emit("ma://palette", payload);
        }
    });
    spawn_dismiss_watcher(app.clone());
}

/// Auto-dismiss the palette if the cursor stays away from it, so an ignored palette never lingers.
/// Mirrors the alert box's mouse-away timer. Exits as soon as the palette is dismissed by any path.
fn spawn_dismiss_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        const POLL: Duration = Duration::from_millis(150);
        const AWAY_AFTER: Duration = Duration::from_secs(4);
        const BUFFER_PX: i32 = 40;
        let mut away_since: Option<Instant> = None;
        loop {
            tokio::time::sleep(POLL).await;
            if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
                return; // dismissed via pick / MB5 toggle / Esc
            }
            let Some(win) = app.get_webview_window("palette") else { return };
            if !win.is_visible().unwrap_or(false) {
                continue;
            }
            let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { continue };
            let rect = foreground::Rect {
                left: pos.x, top: pos.y,
                right: pos.x + size.width as i32, bottom: pos.y + size.height as i32,
            };
            let outside = foreground::cursor_position()
                .map(|(cx, cy)| foreground::cursor_outside(cx, cy, rect, BUFFER_PX))
                .unwrap_or(false);
            if outside {
                if away_since.get_or_insert_with(Instant::now).elapsed() >= AWAY_AFTER {
                    dismiss(&app);
                    return;
                }
            } else {
                away_since = None;
            }
        }
    });
}

/// Frontend has rendered + measured; size the window to content, place it at the cursor, show it.
#[tauri::command]
pub fn palette_ready(app: AppHandle, width: f64, height: f64) {
    if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
        return; // dismissed during the render round-trip; don't show an orphaned palette
    }
    if let Some(win) = app.get_webview_window("palette") {
        let h = height.max(40.0);
        let _ = win.set_size(tauri::LogicalSize::new(width.max(80.0), h));
        // Grow UP from the cursor: anchor the palette's bottom just above the cursor, so it
        // opens over the chat input (which sits at the bottom of the screen) instead of below it.
        // anchor (ax, ay) places the window top-left at (cursor - anchor); ay = h+6 lifts the
        // whole window above the cursor, ax = -6 nudges it slightly right.
        crate::position_box_at_cursor(&app, &win, Some((-6.0, h + 6.0)));
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        // Non-focusing: do NOT steal foreground (VS Code stays active so MB5-again toggles us).
    }
}

/// User clicked a response: read the captured target, dismiss the palette, then restore focus to
/// the captured window and type it + Enter.
#[tauri::command]
pub fn pick_reply(app: AppHandle, text: String) {
    let hwnd = *app.state::<AppState>().reply_hwnd.lock().unwrap();
    dismiss(&app); // hides, marks not-visible, clears reply_hwnd
    if let Some(h) = hwnd {
        #[cfg(windows)]
        foreground::type_text(h, &text, true);
        #[cfg(not(windows))]
        let _ = (h, &text);
    }
}

/// Dismiss without choosing (Esc, best-effort on a non-focusing window).
#[tauri::command]
pub fn palette_dismiss(app: AppHandle) {
    dismiss(&app);
}

/// Frontend finished its warm-up load; hide the off-screen warm window.
#[tauri::command]
pub fn palette_warm_done(app: AppHandle) {
    if let Some(win) = app.get_webview_window("palette") {
        let _ = win.hide();
    }
}

/// Debug helper (tray "Test palette"): show the palette using the current foreground window as
/// the target. Lets us verify rendering/positioning without a real MB5 press.
#[tauri::command]
pub fn trigger_palette(app: AppHandle) {
    #[cfg(windows)]
    let hwnd = foreground::foreground_window_handle().unwrap_or(0);
    #[cfg(not(windows))]
    let hwnd = 0isize;
    request_show(&app, hwnd);
}
