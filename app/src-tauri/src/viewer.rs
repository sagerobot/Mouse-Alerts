//! Pops a picture out of the alert box or the chat. The window is a clear sheet over their monitor, on
//! which the page (`viewer.ts`) grows the picture from where it was clicked.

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

impl Rect {
    pub fn holds(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// How to open: `Opening` in `viewer.ts`. The page with the picture sends it with positions in its window;
/// the sheet's page gets it with positions on the sheet.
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
    /// The window it popped out of.
    from: &'static str,
    /// The alert it is from, in the box.
    alert: Option<u64>,
    /// From when it is asked for: making the window can already take the focus.
    is_open: bool,
    bytes: Vec<u8>,
    opening: Opening,
    /// What the sheet covers, in physical px.
    area: (PhysicalPosition<i32>, PhysicalSize<u32>),
}

#[derive(Default)]
pub struct Viewer(Mutex<Showing>);

/// Pop the picture at `path`, from alert `id`, out of the box.
#[tauri::command]
pub async fn view_picture(app: AppHandle, id: u64, path: String, opening: Opening) -> Result<(), String> {
    let folder = app.state::<Pending>().project_dir(id);
    let bytes = crate::pictures::load(folder.as_ref(), &path).ok_or("not a picture")?;
    pop_out(&app, "box", Some(id), bytes, opening).await
}

/// Pop a picture out of the window `from`. The sheet appears once its page has the picture (`viewer_ready`).
pub async fn pop_out(app: &AppHandle, from: &'static str, alert: Option<u64>, bytes: Vec<u8>, mut opening: Opening) -> Result<(), String> {
    let gone = "its window is gone";
    let win = app.get_webview_window(from).ok_or(gone)?;
    let (Ok(at), Ok(Some(monitor))) = (win.inner_position(), win.current_monitor()) else { return Err(gone.into()) };
    // Not the taskbar: Windows treats a window over the whole monitor as a full-screen app.
    let (area, scale) = (*monitor.work_area(), monitor.scale_factor());
    let offset = ((at.x - area.position.x) as f64 / scale, (at.y - area.position.y) as f64 / scale);
    for rect in [&mut opening.picture, &mut opening.visible] {
        rect.x += offset.0;
        rect.y += offset.1;
    }
    opening.screen = Size { width: area.size.width as f64 / scale, height: area.size.height as f64 / scale };
    *app.state::<Viewer>().0.lock().unwrap() = Showing { from, alert, is_open: true, bytes, opening, area: (area.position, area.size) };

    // One that can't be made is there already, perhaps since a moment ago.
    if app.get_webview_window(LABEL).is_none() && make(app).is_ok() {
        return Ok(());
    }
    app.emit_to(LABEL, "ma://picture", ()).map_err(|e| e.to_string())
}

/// There are pictures to click: have the window ready, since making it can take a second.
#[tauri::command]
pub async fn viewer_prepare(app: AppHandle) -> Result<(), String> {
    if app.get_webview_window(LABEL).is_some() { Ok(()) } else { make(&app) }
}

/// Make the window, hidden. Its page then looks whether there is a picture to show.
fn make(app: &AppHandle) -> Result<(), String> {
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("viewer.html".into()))
        .title("Picture")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false) // or the window with the picture loses the focus
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let app = app.clone();
    win.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            app.state::<Viewer>().0.lock().unwrap().is_open = false;
            app.state::<Pending>().set_viewing(None);
        }
    });
    Ok(())
}

/// Whether a picture of window `from` is popped out.
pub fn is_over(app: &AppHandle, from: &str) -> bool {
    let viewer = app.state::<Viewer>();
    let showing = viewer.0.lock().unwrap();
    showing.is_open && showing.from == from
}

/// The box went away, and its picture goes with it.
pub fn box_closed(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL).filter(|_| is_over(app, "box")) {
        let _ = win.hide();
    }
}

#[tauri::command]
pub fn viewer_opening(viewer: tauri::State<'_, Viewer>) -> Option<Opening> {
    let showing = viewer.0.lock().unwrap();
    showing.is_open.then(|| showing.opening.clone())
}

#[tauri::command]
pub fn viewer_picture(viewer: tauri::State<'_, Viewer>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(viewer.0.lock().unwrap().bytes.clone())
}

/// The page has the picture in place over the one that was clicked: show the sheet.
#[tauri::command]
pub fn viewer_ready(app: AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let (alert, (position, size)) = {
        let viewer = app.state::<Viewer>();
        let showing = viewer.0.lock().unwrap();
        (showing.alert, showing.area)
    };
    app.state::<Pending>().set_viewing(alert);
    let _ = win.set_position(position); // first, because changing monitor can resize the window
    let _ = win.set_size(size);
    let _ = win.show();
    let _ = win.set_focus();
}

/// The picture is back where it came from. `refocus`: and so is the user, rather than somewhere else.
#[tauri::command]
pub fn viewer_closed(app: AppHandle, refocus: bool) {
    let from = {
        let viewer = app.state::<Viewer>();
        let mut showing = viewer.0.lock().unwrap();
        showing.bytes = Vec::new();
        showing.from
    };
    app.state::<Pending>().set_viewing(None);
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
    if let Some(win) = app.get_webview_window(from).filter(|w| refocus && w.is_visible().unwrap_or(false)) {
        let _ = win.set_focus();
    }
    app.state::<Viewer>().0.lock().unwrap().is_open = false;
    if !refocus {
        crate::chat::left(&app, true);
    }
}
