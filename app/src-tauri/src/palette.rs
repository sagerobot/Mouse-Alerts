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
    *app.state::<AppState>().palette_project.lock().unwrap() = None;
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
    let (responses, ai, theme, text_scale, project, retry, can_enhance) = {
        let st = app.state::<AppState>();
        let title = foreground::window_title(hwnd);
        let turns = st.turns.lock().unwrap();
        let project = turns.resolve_project(title.as_deref());
        let (last, ai) = project.as_deref().and_then(|p| turns.get(p))
            .map(|e| (e.last_message.clone(), e.ai_replies.clone().unwrap_or_default()))
            .unwrap_or_default();
        let retry = project.as_deref().and_then(|p| turns.ai_retry_context(p));
        let cfg = st.config.lock().unwrap();
        let can_enhance = cfg.quick_reply.enhance.enabled && cfg.quick_reply.ai.enabled;
        (
            classify::resolve_quick_replies(&last, &cfg.quick_reply),
            ai,
            cfg.theme.clone(),
            cfg.text_scale,
            project,
            retry,
            can_enhance,
        )
    };
    let can_undo = crate::enhance::has_undo(app);
    // This turn's generation never ran or failed (e.g. the benchmark had the endpoint busy):
    // regenerate in the background so the AI section pops in via ai_ready instead of staying
    // missing until the project's next turn. Locks above are dropped; costs one spawn.
    if let (Some(p), Some((turn, exchanges, last_message))) = (project.as_deref(), retry) {
        crate::presenter::spawn_suggestion_generation(
            app, p.to_string(), turn, &last_message, exchanges);
    }
    if responses.is_empty() && ai.is_empty() && !can_enhance && !can_undo {
        return;
    }
    *app.state::<AppState>().palette_project.lock().unwrap() = project;
    *app.state::<AppState>().reply_hwnd.lock().unwrap() = Some(hwnd);
    PALETTE_VISIBLE.store(true, Ordering::Relaxed);
    let payload = json!({ "responses": responses, "ai": ai, "theme": theme, "textScale": text_scale,
                          "canEnhance": can_enhance, "canUndo": can_undo });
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

/// A background generation finished. Store it (dropped if the turn was superseded); if the
/// palette is up and showing this project, push the AI section live. Returns whether the
/// result was stored — the caller gates the alert-box summary push on it, so a stale
/// generation can neither pop into the palette nor into the Notification box.
pub fn ai_ready(app: &AppHandle, project: &str, turn: u64, replies: Vec<String>, summary: Option<String>) -> bool {
    let st = app.state::<AppState>();
    if !st.turns.lock().unwrap().store_ai(project, turn, replies.clone(), summary) {
        return false; // stale — a newer turn owns this project now
    }
    if replies.is_empty() {
        return true; // summary-only result: stored, but nothing to push at the palette
    }
    if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
        return true;
    }
    if st.palette_project.lock().unwrap().as_deref() != Some(project) {
        return true;
    }
    let payload = json!({ "replies": replies });
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.emit("ma://palette-ai", payload);
        }
    });
    true
}

/// Frontend re-measured after the AI section popped in: resize KEEPING THE BOTTOM EDGE anchored
/// (the palette grows up from the cursor; palette_ready would re-anchor at the CURRENT cursor
/// position, teleporting a palette the user is about to click).
#[tauri::command]
pub fn palette_grow(app: AppHandle, width: f64, height: f64) {
    if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
        return;
    }
    if let Some(win) = app.get_webview_window("palette") {
        if let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) {
            let scale = win.scale_factor().unwrap_or(1.0);
            let new_w = ((width.max(80.0)) * scale).ceil() as u32;
            let new_h = ((height.max(40.0)) * scale).ceil() as u32;
            let bottom = pos.y + size.height as i32;
            let _ = win.set_size(tauri::PhysicalSize::new(new_w, new_h));
            let _ = win.set_position(tauri::PhysicalPosition::new(pos.x, bottom - new_h as i32));
        }
    }
}
