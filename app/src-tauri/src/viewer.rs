//! Pops a picture out of the alert box. The window is a clear sheet over the box's monitor, on which
//! the page (`viewer.ts`) grows the picture from where it was clicked.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::presenter::Pending;

pub const LABEL: &str = "viewer";

/// In CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// How to open: `Opening` in `viewer.ts`. The box's page sends it with positions in the box; the
/// sheet's page gets it with positions on the sheet.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Opening {
    picture: Rect,
    visible: Rect,
    #[serde(default)]
    screen: Size,
    accent: String,
    still: bool,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Size {
    width: f64,
    height: f64,
}

#[derive(Default)]
struct Showing {
    alert: u64,
    bytes: Vec<u8>,
    opening: Opening,
    /// What the sheet covers, in physical px.
    area: (PhysicalPosition<i32>, PhysicalSize<u32>),
}

#[derive(Default)]
pub struct Viewer(Mutex<Showing>);

/// Pop the picture at `path`, from alert `id`, out of the box. The sheet appears once its page has the
/// picture (`viewer_ready`).
#[tauri::command]
pub async fn view_picture(app: AppHandle, id: u64, path: String, mut opening: Opening) -> Result<(), String> {
    let pending = app.state::<Pending>();
    let bytes = crate::pictures::load(pending.project_dir(id).as_ref(), &path).ok_or("not a picture")?;

    let gone = "the box is gone";
    let boxed = app.get_webview_window("box").ok_or(gone)?;
    let (Ok(at), Ok(Some(monitor))) = (boxed.inner_position(), boxed.current_monitor()) else { return Err(gone.into()) };
    // Not the taskbar: Windows treats a window over the whole monitor as a full-screen app.
    let (area, scale) = (*monitor.work_area(), monitor.scale_factor());
    let offset = ((at.x - area.position.x) as f64 / scale, (at.y - area.position.y) as f64 / scale);
    for rect in [&mut opening.picture, &mut opening.visible] {
        rect.x += offset.0;
        rect.y += offset.1;
    }
    opening.screen = Size { width: area.size.width as f64 / scale, height: area.size.height as f64 / scale };
    *app.state::<Viewer>().0.lock().unwrap() = Showing { alert: id, bytes, opening, area: (area.position, area.size) };

    if app.get_webview_window(LABEL).is_some() {
        return app.emit_to(LABEL, "ma://picture", ()).map_err(|e| e.to_string());
    }
    let win = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("viewer.html".into()))
        .title("Picture")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let app = app.clone();
    win.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            app.state::<Pending>().set_viewing(None);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn viewer_opening(viewer: tauri::State<'_, Viewer>) -> Opening {
    viewer.0.lock().unwrap().opening.clone()
}

#[tauri::command]
pub fn viewer_picture(viewer: tauri::State<'_, Viewer>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(viewer.0.lock().unwrap().bytes.clone())
}

/// The page has the picture in place over the one in the box: show the sheet.
#[tauri::command]
pub fn viewer_ready(app: AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let (alert, (position, size)) = {
        let viewer = app.state::<Viewer>();
        let showing = viewer.0.lock().unwrap();
        (showing.alert, showing.area)
    };
    app.state::<Pending>().set_viewing(Some(alert));
    let _ = win.set_position(position); // first, because changing monitor can resize the window
    let _ = win.set_size(size);
    let _ = win.show();
    let _ = win.set_focus();
}

/// The picture is back in the box.
#[tauri::command]
pub fn viewer_closed(app: AppHandle, refocus: bool) {
    app.state::<Viewer>().0.lock().unwrap().bytes = Vec::new();
    app.state::<Pending>().set_viewing(None);
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
    if let Some(boxed) = app.get_webview_window("box").filter(|w| refocus && w.is_visible().unwrap_or(false)) {
        let _ = boxed.set_focus();
    }
}
