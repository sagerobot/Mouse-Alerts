//! Tray-anchored settings panel: positioning + show/hide/toggle.

use tauri::{Manager, PhysicalPosition};

/// The configured theme, stored at startup so the settings webview can read it.
pub struct ThemeName(pub String);

#[tauri::command]
pub fn get_theme(theme: tauri::State<ThemeName>) -> String {
    theme.0.clone()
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

pub fn toggle_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            show_settings(app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
