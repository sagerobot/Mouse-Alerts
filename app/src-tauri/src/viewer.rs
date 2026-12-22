//! The window that shows one picture from the alert box large.

use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::presenter::Pending;

const LABEL: &str = "viewer";

/// The picture on show.
#[derive(Default)]
pub struct Viewer(Mutex<Vec<u8>>);

/// Show the picture at `path`, from alert `id`, in the picture window. The window sizes itself and
/// appears once its page has the picture (`viewer_ready`).
#[tauri::command]
pub async fn view_picture(app: AppHandle, id: u64, path: String) -> Result<(), String> {
    let pending = app.state::<Pending>();
    let bytes = crate::pictures::load(pending.project_dir(id).as_ref(), &path).ok_or("not a picture")?;
    *app.state::<Viewer>().0.lock().unwrap() = bytes;
    pending.set_viewing(Some(id));

    let title = path.rsplit(['/', '\\']).next().unwrap_or_default();
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.set_title(title);
        return app.emit_to(LABEL, "ma://picture", ()).map_err(|e| e.to_string());
    }
    let win = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("viewer.html".into()))
        .title(title)
        .always_on_top(true) // the box is, and a full-screen video may be behind it
        .visible(false)
        .background_color(tauri::window::Color(0x1a, 0x1a, 0x1a, 0xff))
        .build()
        .map_err(|e| {
            pending.set_viewing(None);
            e.to_string()
        })?;
    let app = app.clone();
    win.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            app.state::<Pending>().set_viewing(None);
            app.state::<Viewer>().0.lock().unwrap().clear();
        }
    });
    Ok(())
}

#[tauri::command]
pub fn viewer_picture(viewer: tauri::State<'_, Viewer>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(viewer.0.lock().unwrap().clone())
}

/// The page has loaded a picture of this size: fit the window to it, on the box's monitor.
#[tauri::command]
pub fn viewer_ready(app: AppHandle, width: u32, height: u32) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    // A window the user has already placed stays where it is.
    if !win.is_visible().unwrap_or(false) {
        let monitor = app.get_webview_window("box").and_then(|b| b.current_monitor().ok().flatten());
        if let Some(m) = monitor {
            let (p, s) = (*m.position(), *m.size());
            let _ = win.set_position(p); // first, because changing monitor can resize the window
            let (w, h) = window_size((width, height), (s.width, s.height));
            let _ = win.set_size(PhysicalSize::new(w, h));
            let outer = win.outer_size().unwrap_or(PhysicalSize::new(w, h));
            let _ = win.set_position(PhysicalPosition::new(
                p.x + (s.width as i32 - outer.width as i32) / 2,
                p.y + (s.height as i32 - outer.height as i32) / 2,
            ));
        }
    }
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
}

/// As large as the picture, within reason: room for the title bar and taskbar, and never tiny.
fn window_size(picture: (u32, u32), screen: (u32, u32)) -> (u32, u32) {
    let (w, h) = (picture.0 as f64, picture.1 as f64);
    let (most_w, most_h) = (screen.0 as f64 * 0.9, screen.1 as f64 * 0.85);
    let scale = (most_w / w).min(most_h / h).min(1.0);
    ((w * scale).max(320.0).min(most_w) as u32, (h * scale).max(240.0).min(most_h) as u32)
}

#[cfg(test)]
mod tests {
    use super::window_size;

    #[test]
    fn fits_the_screen_and_is_never_tiny() {
        assert_eq!(window_size((800, 600), (3440, 1440)), (800, 600));
        assert_eq!(window_size((10, 10), (1920, 1080)), (320, 240));
        assert_eq!(window_size((4000, 2000), (2000, 2000)), (1800, 900));
        assert_eq!(window_size((1000, 20_000), (1000, 1000)), (320, 850)); // a very long screenshot
    }
}
