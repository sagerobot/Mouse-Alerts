//! What an agent is doing and what was said, read from the agent's own files (`transcript`): the glimpse
//! in the dock, and the chat window (`chat.ts`), which can also write to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use classify::ChatSize;
use serde_json::{json, Value};
use server::reply::Reply;
use server::transcript::{Homes, Transcript};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::news::News;
use crate::presenter::Pending;
use crate::settings_window::AppState;

const LABEL: &str = "chat";

/// The dock only needs the gist of what an agent said.
const SAID_CHARS: usize = 600;
/// Without touching the mouse or keyboard for this long, the user may not be there to read.
const AWAY: std::time::Duration = std::time::Duration::from_secs(120);

#[derive(Default)]
pub struct Chats {
    /// The sessions that were looked at.
    known: Mutex<HashMap<String, Arc<Mutex<Transcript>>>>,
    /// The one in the window.
    shown: Mutex<String>,
    making: tokio::sync::Mutex<()>,
    /// The window the user was in when it popped out.
    before: Mutex<Option<isize>>,
    /// The middle of the dock it popped out of, in physical px down the desktop.
    level: Mutex<f64>,
}

fn homes() -> Option<Homes> {
    let home = dirs::home_dir()?;
    let at = |variable: &str, usual: &str| std::env::var_os(variable).map_or_else(|| home.join(usual), PathBuf::from);
    Some(Homes { omp: at("PI_CODING_AGENT_DIR", ".omp/agent"), claude: at("CLAUDE_CONFIG_DIR", ".claude") })
}

/// Look at what `session` has done up to now.
pub async fn read<T: Send + 'static>(
    app: &AppHandle, session: String, look: impl FnOnce(&mut Transcript, &Homes) -> T + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    let work = move || {
        let homes = homes().ok_or("no home folder")?;
        let chats = app.state::<Chats>();
        let known = chats.known.lock().unwrap().get(&session).cloned();
        let transcript = match known {
            Some(transcript) => transcript,
            None => {
                let (agent, file) = homes.find(&session).ok_or("This session keeps no history.")?;
                let mut all = chats.known.lock().unwrap();
                let shown = chats.shown.lock().unwrap().clone();
                all.retain(|other, _| *other == shown || crate::dock::is_listed(&app, other));
                all.entry(session).or_insert_with(|| Arc::new(Mutex::new(Transcript::new(agent, file)))).clone()
            }
        };
        let mut transcript = transcript.lock().unwrap();
        transcript.update().map_err(|e| e.to_string())?;
        Ok(look(&mut transcript, &homes))
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// What `session` is up to: `Glimpse` in `dock-ui.ts`.
#[tauri::command]
pub async fn glimpse(app: AppHandle, session: String) -> Result<Value, String> {
    let started = crate::dock::started(&app, &session);
    let writable = app.state::<Pending>().replies.can_reach(&session);
    let (this, more) = (session.clone(), app.clone());
    let (mut glimpse, unread) = read(&app, session, move |t, _| (t.glimpse(started), more.state::<News>().messages(&this, t))).await?;
    if let Some(said) = &mut glimpse.said {
        *said = said.chars().take(SAID_CHARS).collect();
    }
    let mut glimpse = json!(glimpse);
    glimpse["writable"] = json!(writable);
    glimpse["unread"] = json!(unread);
    Ok(glimpse)
}

// ---- the window: the dock, popped out ----

/// Show the conversation of `session`. False if there is none on this PC.
pub async fn open(app: &AppHandle, session: &str) -> Result<bool, String> {
    if read(app, session.to_string(), |_, _| ()).await.is_err() {
        return Ok(false);
    }
    *app.state::<Chats>().shown.lock().unwrap() = session.to_string();
    if !make(app).await? {
        let _ = app.emit_to(LABEL, "ma://chat", ());
    } // a new page looks for itself
    Ok(true)
}

/// Make the window, hidden: that can take seconds, so it's done before the user wants it. False if there
/// already is one.
pub async fn make(app: &AppHandle) -> Result<bool, String> {
    let chats = app.state::<Chats>();
    let _one_at_a_time = chats.making.lock().await;
    if app.get_webview_window(LABEL).is_some() {
        return Ok(false);
    }
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("chat.html".into()))
        .title("Agents' chat")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false) // until its page asks: `chat_pop`
        .build()
        .map_err(|e| e.to_string())?;
    let app = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Focused(false) if !crate::viewer::is_over(&app, LABEL) => left(&app),
        WindowEvent::ScaleFactorChanged { .. } => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { place(&app) }); // see `dock::create`
        }
        _ => {}
    });
    Ok(true)
}

/// The user went to another window.
pub fn left(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "ma://chat-away", ());
}

/// The size of the window on a monitor of size `whole`, in CSS px, with room for its shadow.
fn size(app: &AppHandle, whole: (f64, f64)) -> (f64, f64) {
    const USUAL: (f64, f64) = (740.0, 960.0);
    let chosen = app.state::<AppState>().config.lock().unwrap().chat_size;
    let (width, height) = chosen.map_or((USUAL.0, USUAL.1.min(whole.1 * 0.9)), |s| (s.width, s.height));
    (within(width, SMALLEST.0, whole.0), within(height, SMALLEST.1, whole.1))
}

const SMALLEST: (f64, f64) = (430.0, 380.0);

fn within(size: f64, smallest: f64, whole: f64) -> f64 {
    size.max(smallest).min(whole)
}

fn place(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        crate::dock::put(app, &win, |whole| size(app, whole), 0.0);
    }
}

/// How far below the middle of the window the dock is, in CSS px: near the end of the screen it can't
/// sit level with it.
fn below(app: &AppHandle, win: &WebviewWindow) -> f64 {
    let level = *app.state::<Chats>().level.lock().unwrap();
    match (middle(win), win.scale_factor()) {
        (Some(middle), Ok(scale)) => (level - middle) / scale,
        _ => 0.0,
    }
}

fn middle(win: &WebviewWindow) -> Option<f64> {
    Some(win.outer_position().ok()?.y as f64 + win.outer_size().ok()?.height as f64 / 2.0)
}

/// How tall a window around `middle` is when its lower end is at `end`: as [`crate::dock::beside`] places
/// it, it grows both ways until the other end is at the end of the screen.
fn reaching(end: f64, middle: f64) -> f64 {
    if end < 2.0 * middle { 2.0 * (end - middle) } else { end }
}

/// The user drags an edge of the window: the `side` away from the dock, and/or the upper (-1) or lower (1)
/// `end`. They hold it (`x`, `y`) CSS px in from those. Returns the new [`below`].
#[tauri::command]
pub fn chat_resize(app: AppHandle, side: bool, end: i8, x: f64, y: f64) -> f64 {
    let Some(win) = app.get_webview_window(LABEL) else { return 0.0 };
    if let (Some((monitor, right, level)), Ok(cursor)) = (crate::dock::home(&app), app.cursor_position()) {
        let (area, scale) = (monitor.work_area(), monitor.scale_factor());
        let whole = (area.size.width as f64 / scale, area.size.height as f64 / scale);
        let across = (cursor.x - area.position.x as f64) / scale;
        let down = (cursor.y - area.position.y as f64) / scale;
        let (mut width, mut height) = size(&app, whole);
        if side {
            width = within(if right { whole.0 - across } else { across } + x, SMALLEST.0, whole.0);
        }
        if end != 0 {
            let (to, level) = if end > 0 { (down, level) } else { (whole.1 - down, 1.0 - level) };
            height = within(reaching(to + y, level * whole.1), SMALLEST.1, whole.1);
        }
        {
            let st = app.state::<AppState>();
            let mut cfg = st.config.lock().unwrap();
            // What isn't dragged stays as chosen, also if this monitor is too small for it.
            let chosen = cfg.chat_size.unwrap_or(ChatSize { width, height });
            cfg.chat_size = Some(ChatSize {
                width: if side { width } else { chosen.width },
                height: if end != 0 { height } else { chosen.height },
            });
        }
        if let (Some((at, size)), Ok(hwnd)) = (crate::dock::spot(&app, |whole| size(&app, whole), 0.0), win.hwnd()) {
            foreground::place_window(hwnd.0 as isize, (at.x, at.y), (size.width, size.height));
        }
    }
    below(&app, &win)
}

/// They let go of it: remember the size.
#[tauri::command]
pub fn chat_resized(app: AppHandle) {
    crate::settings_window::persist(&app.state::<AppState>().config.lock().unwrap());
}

/// The page is ready to come out of the edge, over the dock. Returns [`below`].
#[tauri::command]
pub fn chat_pop(app: AppHandle) -> f64 {
    let Some(win) = app.get_webview_window(LABEL) else { return 0.0 };
    if !win.is_visible().unwrap_or(false) {
        *app.state::<Chats>().before.lock().unwrap() = foreground::foreground_window_handle();
        place(&app);
    }
    if let Some(level) = app.get_webview_window(crate::dock::LABEL).and_then(|dock| middle(&dock)) {
        *app.state::<Chats>().level.lock().unwrap() = level;
    }
    let below = below(&app, &win);
    let _ = win.show();
    let _ = win.set_always_on_top(true);
    let _ = win.set_focus();
    crate::dock::set_popped(&app, true);
    below
}

/// It has slid back into the edge. `refocus`: the user goes back to the window they came from.
#[tauri::command]
pub fn chat_tuck(app: AppHandle, refocus: bool) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
    crate::dock::set_popped(&app, false);
    let before = app.state::<Chats>().before.lock().unwrap().take();
    if let Some(window) = before.filter(|_| refocus) {
        foreground::focus_window(window);
    }
}

/// The session the window should show; empty if the user hasn't opened one.
#[tauri::command]
pub fn chat_session(app: AppHandle) -> String {
    app.state::<Chats>().shown.lock().unwrap().clone()
}

/// What changed in the conversation since `since`: `News` in `chat-ui.ts`.
#[tauri::command]
pub async fn chat_read(app: AppHandle, session: String, since: u64) -> Result<Value, String> {
    let started = crate::dock::started(&app, &session);
    let (writable, guess) = {
        let replies = &app.state::<Pending>().replies;
        (replies.can_reach(&session), replies.guessed(&session))
    };
    *app.state::<Chats>().shown.lock().unwrap() = session.clone();
    let to = app.clone();
    let (this, more) = (session.clone(), app.clone());
    let (is_new, answer) = read(&app, session, move |t, _| {
        let news = more.state::<News>();
        let is_new = news.take_in(&this, t);
        let work = t.glimpse(started);
        let (quick, quick_default) = work.said.as_deref()
            .map_or((None, false), |said| crate::presenter::quick_replies_to(&to, said));
        let (all, items) = t.conversation(since);
        (is_new, json!({
            "version": t.version(), "all": all, "items": items, "work": work, "writable": writable,
            "quickReplies": quick, "quickDefault": quick_default, "guess": guess,
            "unread": news.places(&this, t), "away": foreground::idle() > AWAY,
        }))
    }).await?;
    if is_new {
        crate::dock::changed(&app);
    }
    Ok(answer)
}

/// A picture of the conversation, or a file that a message in it shows.
#[tauri::command]
pub async fn chat_picture(app: AppHandle, session: String, name: String) -> Result<tauri::ipc::Response, String> {
    picture(&app, session, name).await.map(tauri::ipc::Response::new)
}

async fn picture(app: &AppHandle, session: String, name: String) -> Result<Vec<u8>, String> {
    let find = move |t: &mut Transcript, homes: &Homes| {
        t.picture(&name, homes).or_else(|| crate::pictures::load(t.cwd().as_ref(), &name))
    };
    read(app, session, find).await?.ok_or_else(|| "not a picture".into())
}

/// Pop that picture out over the screen.
#[tauri::command]
pub async fn chat_view_picture(app: AppHandle, session: String, name: String, opening: crate::viewer::Opening) -> Result<(), String> {
    let bytes = picture(&app, session, name).await?;
    crate::viewer::pop_out(&app, LABEL, None, bytes, opening).await
}

/// Send `text` to `session`. An error means it was NOT sent.
#[tauri::command]
pub async fn chat_write(app: AppHandle, session: String, text: String, pictures: Vec<String>) -> Result<(), String> {
    let replies = app.state::<Pending>().replies.clone();
    let (written, from) = (text.clone(), crate::news::extent(&app, &session).await);
    replies.write(&session, Reply { text, pictures }).await?;
    crate::news::wrote(&app, &session, written, from);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{PhysicalPosition, PhysicalSize};

    #[test]
    fn the_dragged_end_stays_under_the_mouse() {
        let area = (PhysicalPosition::new(0, 0), PhysicalSize::new(2000, 1000));
        for level in [0.0, 0.2, 0.5, 0.9] {
            for end in [950, 1000] {
                let height = reaching(end as f64, level * 1000.0).round() as u32;
                let top = crate::dock::beside(area, false, level, PhysicalSize::new(700, height), 0).y;
                assert_eq!(top + height as i32, end, "{level}");
            }
        }
    }
}
