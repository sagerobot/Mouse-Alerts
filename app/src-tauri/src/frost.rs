//! Frosted glass behind the alert and the chat, for a theme that wants it. See `foreground::frost`; the pages say where (`frost.ts`).

use std::cell::RefCell;
use std::collections::HashMap;

use foreground::frost::{is_on, Frost, Pane};
use tauri::WebviewWindow;

thread_local! {
    /// By window, with its handle: one can be made anew.
    static WINDOWS: RefCell<HashMap<String, (isize, Frost)>> = RefCell::default();
}

#[derive(serde::Deserialize)]
pub struct Fade {
    shows: bool,
    delay: u32,
    ms: u32,
}

/// Blur what is behind `panes` of the page that asks. False if Windows doesn't, and the page needs a denser color.
/// Not async, so it runs on the thread of the windows.
#[tauri::command]
pub fn frost(window: WebviewWindow, panes: Vec<Pane>, fade: Option<Fade>) -> bool {
    let Ok(hwnd) = window.hwnd().map(|h| h.0 as isize) else { return false };
    let is_wanted = !panes.is_empty() && is_on();
    let done = WINDOWS.with_borrow_mut(|windows| {
        if windows.get(window.label()).is_none_or(|(of, _)| *of != hwnd) {
            if !is_wanted {
                return Ok(());
            }
            windows.insert(window.label().into(), (hwnd, Frost::new(hwnd)?));
        }
        let Some((_, frost)) = windows.get_mut(window.label()) else { return Ok(()) };
        if !is_wanted {
            return frost.set(&[]);
        }
        frost.set(&panes)?;
        fade.map_or(Ok(()), |f| frost.fade(f.shows, f.delay, f.ms))
    });
    if let Err(e) = &done {
        crate::boxlog::log(&format!("frost: {}: {e}", window.label()));
    }
    is_wanted && done.is_ok()
}
