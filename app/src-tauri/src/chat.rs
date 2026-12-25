//! What an agent is doing and what was said, read from the agent's own files (`transcript`): the glimpse
//! in the dock, and the chat window (`chat.ts`), which can also write to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use classify::{ChatSize, DockShape};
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
pub const AWAY: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Chats {
    /// The sessions that were looked at.
    known: Mutex<HashMap<String, Arc<Mutex<Transcript>>>>,
    /// The one in the window; empty while that shows something else.
    shown: Mutex<String>,
    /// When it last went back into the edge.
    tucked: Mutex<Option<Instant>>,
    /// What else the user wants to see when it comes out: `new` or `past`.
    view: Mutex<String>,
    making: tokio::sync::Mutex<()>,
    /// The window the user was in when it popped out.
    before: Mutex<Option<isize>>,
    /// The middle of the dock it popped out of, in physical px down the desktop.
    level: Mutex<f64>,
    /// How far the drawer sticks out of the chat, in CSS px; 0 while it is shut.
    drawer: Mutex<f64>,
}

pub fn homes() -> Option<Homes> {
    let home = dirs::home_dir()?;
    let at = |variable: &str, usual: &str| std::env::var_os(variable).map_or_else(|| home.join(usual), PathBuf::from);
    Some(Homes { omp: at("PI_CODING_AGENT_DIR", ".omp/agent"), claude: at("CLAUDE_CONFIG_DIR", ".claude"), own: dirs::config_dir()?.join("mouse-alerts").join("chats") })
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

/// What `session` is up to: `Glimpse` in `dock-ui.ts`. With `chat`, also what was said last.
#[tauri::command]
pub async fn glimpse(app: AppHandle, session: String, chat: Option<bool>) -> Result<Value, String> {
    let chat = chat.unwrap_or(false);
    if let Some(project) = crate::room::project_of(&session) {
        return Ok(crate::room::glimpse(&app, project, chat));
    }
    let started = crate::dock::started(&app, &session);
    let writable = app.state::<Pending>().replies.can_reach(&session) || crate::omp::has(&app, &session);
    let (this, more, its) = (session.clone(), app.clone(), session.clone());
    let (mut glimpse, unread, recent, cache) = read(&app, session, move |t, _| {
        let news = more.state::<News>();
        (t.glimpse(started), news.messages(&this, t), chat.then(|| news.recent(&this, t)), crate::warm::shown(&more, &this, t.cache()))
    }).await?;
    if let Some(said) = &mut glimpse.said {
        *said = said.chars().take(SAID_CHARS).collect();
    }
    let mut glimpse = json!(glimpse);
    crate::dock::mark_asking(&crate::dock::asked(&app, &its), &mut glimpse);
    glimpse["writable"] = json!(writable);
    glimpse["cache"] = json!(cache);
    glimpse["unread"] = json!(unread);
    glimpse["recent"] = json!(recent);
    Ok(glimpse)
}

// ---- the window: the dock, popped out ----

/// Show the conversation of `session`. False if there is none on this PC.
pub async fn open(app: &AppHandle, session: &str) -> Result<bool, String> {
    if let Some(project) = crate::room::project_of(session) {
        crate::room::show(app, project);
        return come_out(app, session, "").await.map(|()| true);
    }
    if !crate::omp::has(app, session) && read(app, session.to_string(), |_, _| ()).await.is_err() {
        return Ok(false);
    }
    crate::dock::hide(app, session, false);
    come_out(app, session, "").await?;
    Ok(true)
}

async fn come_out(app: &AppHandle, session: &str, view: &str) -> Result<(), String> {
    {
        let chats = app.state::<Chats>();
        *chats.shown.lock().unwrap() = session.to_string();
        *chats.view.lock().unwrap() = view.to_string();
    }
    if !make(app).await? {
        let _ = app.emit_to(LABEL, "ma://chat", ());
    } // a new page looks for itself
    Ok(())
}

/// Show where to start an agent (`new`), or the chats of before (`past`).
#[tauri::command]
pub async fn chat_home(app: AppHandle, view: String) -> Result<(), String> {
    come_out(&app, "", &view).await
}

pub fn show_settings(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = come_out(&app, "", "settings").await {
            crate::boxlog::log(&format!("settings: no window: {e}"));
        }
    });
}

/// The user clicked the tray icon.
pub fn toggle_settings(app: &AppHandle) {
    /// That click took the focus from the window already, which closed it.
    const JUST_NOW: Duration = Duration::from_millis(400);
    let chats = app.state::<Chats>();
    let is_it = *chats.view.lock().unwrap() == "settings";
    if is_it && crate::dock::is_popped(app) {
        let _ = app.emit_to(LABEL, "ma://chat-tuck", ());
    } else if !(is_it && chats.tucked.lock().unwrap().is_some_and(|at| at.elapsed() < JUST_NOW)) {
        show_settings(app);
    }
}

/// Whether the user has the conversation of `session` in front of them.
pub fn is_showing(app: &AppHandle, session: &str) -> bool {
    crate::dock::is_popped(app) && *app.state::<Chats>().shown.lock().unwrap() == session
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
        WindowEvent::Focused(false) if !crate::viewer::is_over(&app, LABEL) => left(&app, foreground::is_switching()),
        WindowEvent::ScaleFactorChanged { .. } => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { place(&app) }); // see `dock::create`
        }
        _ => {}
    });
    Ok(true)
}

/// Another window came in front. `by_user`: they went there, as far as we can tell.
pub fn left(app: &AppHandle, by_user: bool) {
    let _ = app.emit_to(LABEL, "ma://chat-away", by_user);
}

/// Another program came in front by itself: go back to where the user was typing. False if Windows won't have it.
#[tauri::command]
pub async fn chat_take_back(app: AppHandle) -> bool {
    let Some(hwnd) = app.get_webview_window(LABEL).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize) else { return false };
    // Windows can refuse, or let the other program have it once more while that is still coming up.
    const TRIES: u32 = 8;
    const APART: Duration = Duration::from_millis(60);
    let mut stays = 0;
    for _ in 0..TRIES {
        if foreground::is_switching() {
            return false;
        }
        if foreground::foreground_window_handle() == Some(hwnd) {
            stays += 1;
            if stays == 2 {
                if let Some(win) = app.get_webview_window(LABEL) {
                    let _ = win.as_ref().set_focus(); // its page: the window can come back without it
                }
                return true;
            }
        } else {
            stays = 0;
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::take_back(hwnd)).await;
            if let Some(win) = app.get_webview_window(LABEL) {
                let _ = win.set_focus(); // and its page
            }
        }
        tokio::time::sleep(APART).await;
    }
    foreground::foreground_window_handle() == Some(hwnd)
}

/// The size of the window on a monitor of size `whole`, in CSS px: the chat, and the drawer on its far side.
fn size(app: &AppHandle, whole: (f64, f64)) -> (f64, f64) {
    let ((width, height), drawer) = (chat_size(app, whole), *app.state::<Chats>().drawer.lock().unwrap());
    if is_flat(app) { (width, (height + drawer).min(whole.1)) } else { ((width + drawer).min(whole.0), height) }
}

/// That of the chat, with room for its shadow.
fn chat_size(app: &AppHandle, whole: (f64, f64)) -> (f64, f64) {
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

/// Whether the dock is a row along the top or bottom.
fn is_flat(app: &AppHandle) -> bool {
    crate::dock::home(app).is_some_and(|(_, p)| matches!(p.shape, DockShape::Top | DockShape::Bottom))
}

/// How far below the middle of the window the dock is (or right of it, for a row), in CSS px: near the end
/// of the screen it can't sit level with it. From a corner the bubbles come to the middle.
fn below(app: &AppHandle, win: &WebviewWindow) -> f64 {
    if crate::dock::home(app).is_some_and(|(_, p)| p.shape == DockShape::Corner) {
        return 0.0;
    }
    let level = *app.state::<Chats>().level.lock().unwrap();
    match (middle(win, is_flat(app)), win.scale_factor()) {
        (Some(middle), Ok(scale)) => (level - middle) / scale,
        _ => 0.0,
    }
}

fn middle(win: &WebviewWindow, flat: bool) -> Option<f64> {
    let (at, size) = (win.outer_position().ok()?, win.outer_size().ok()?);
    Some(if flat { at.x as f64 + size.width as f64 / 2.0 } else { at.y as f64 + size.height as f64 / 2.0 })
}

/// How long a window around `middle` is when its far end is at `end`: as [`crate::dock::beside`] places
/// it, it grows both ways until the other end is at the end of the screen.
fn reaching(end: f64, middle: f64) -> f64 {
    if end < 2.0 * middle { 2.0 * (end - middle) } else { end }
}

/// The user drags an edge of the window: the `side` away from the dock, and/or the upper or left (-1) or
/// lower or right (1) `end`. They hold it `x` and `y` CSS px in from those. Returns the new [`below`].
#[tauri::command]
pub fn chat_resize(app: AppHandle, side: bool, end: i8, x: f64, y: f64) -> f64 {
    let Some(win) = app.get_webview_window(LABEL) else { return 0.0 };
    if let (Some((monitor, place)), Ok(cursor)) = (crate::dock::home(&app), app.cursor_position()) {
        let (area, scale) = (monitor.work_area(), monitor.scale_factor());
        let whole = (area.size.width as f64 / scale, area.size.height as f64 / scale);
        let across = (cursor.x - area.position.x as f64) / scale;
        let down = (cursor.y - area.position.y as f64) / scale;
        let (mut width, mut height) = chat_size(&app, whole);
        let x = x - *app.state::<Chats>().drawer.lock().unwrap();
        let along = |at: f64, whole: f64| {
            let (to, level) = if end > 0 { (at, place.y) } else { (whole - at, 1.0 - place.y) };
            reaching(to + y, level * whole)
        };
        let flat = is_flat(&app);
        let (wide, tall) = if flat { (end != 0, side) } else { (side, end != 0) };
        if side {
            match place.shape {
                DockShape::Top => height = down + x,
                DockShape::Bottom => height = whole.1 - down + x,
                _ => width = if place.right { whole.0 - across } else { across } + x,
            }
        }
        if end != 0 {
            if flat { width = along(across, whole.0) } else { height = along(down, whole.1) }
        }
        (width, height) = (within(width, SMALLEST.0, whole.0), within(height, SMALLEST.1, whole.1));
        {
            let st = app.state::<AppState>();
            let mut cfg = st.config.lock().unwrap();
            // What isn't dragged stays as chosen, also if this monitor is too small for it.
            let chosen = cfg.chat_size.unwrap_or(ChatSize { width, height });
            cfg.chat_size = Some(ChatSize {
                width: if wide { width } else { chosen.width },
                height: if tall { height } else { chosen.height },
            });
        }
        if let (Some((at, size)), Ok(hwnd)) = (crate::dock::spot(&app, |whole| size(&app, whole), 0.0), win.hwnd()) {
            foreground::place_window(hwnd.0 as isize, (at.x, at.y), (size.width, size.height));
        }
    }
    below(&app, &win)
}

/// The drawer comes out this far, or goes back (0). Returns the new [`below`].
#[tauri::command]
pub fn chat_drawer(app: AppHandle, room: f64) -> f64 {
    const MOST: f64 = 600.0;
    *app.state::<Chats>().drawer.lock().unwrap() = room.clamp(0.0, MOST);
    let Some(win) = app.get_webview_window(LABEL) else { return 0.0 };
    if let (Some((at, size)), Ok(hwnd)) = (crate::dock::spot(&app, |whole| size(&app, whole), 0.0), win.hwnd()) {
        foreground::place_window(hwnd.0 as isize, (at.x, at.y), (size.width, size.height));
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
    // Without a dock (switched off), the bubbles are in the middle.
    let dock = app.get_webview_window(crate::dock::LABEL).unwrap_or_else(|| win.clone());
    if let Some(level) = middle(&dock, is_flat(&app)) {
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
    *app.state::<Chats>().tucked.lock().unwrap() = Some(Instant::now());
    let before = app.state::<Chats>().before.lock().unwrap().take();
    if let Some(window) = before.filter(|_| refocus) {
        foreground::focus_window(window);
    }
}

/// What the window should show: a session, or something else. Both are empty if the user hasn't opened any.
#[tauri::command]
pub fn chat_session(app: AppHandle) -> Value {
    let chats = app.state::<Chats>();
    let (session, view) = (chats.shown.lock().unwrap().clone(), chats.view.lock().unwrap().clone());
    json!({ "session": session, "view": view })
}

/// What a step did exactly.
#[tauri::command]
pub async fn chat_step(app: AppHandle, session: String, number: usize) -> Result<Value, String> {
    read(&app, session, move |t, _| t.step(number)).await?.map(|d| json!(d)).ok_or_else(|| "It isn't in the file.".into())
}

/// What changed in the conversation since `since`: `News` in `chat-ui.ts`.
#[tauri::command]
pub async fn chat_read(app: AppHandle, session: String, since: u64) -> Result<Value, String> {
    if let Some(project) = crate::room::project_of(&session) {
        *app.state::<Chats>().shown.lock().unwrap() = session.clone();
        return Ok(crate::room::read(&app, project, since));
    }
    let started = crate::dock::started(&app, &session);
    let (writable, guess) = {
        let replies = &app.state::<Pending>().replies;
        (replies.can_reach(&session), replies.guessed(&session))
    };
    let asks = crate::dock::asked(&app, &session);
    let folder = crate::omp::folder(&app, &session);
    let is_background = folder.is_some() || crate::crew::sleeps(&app, &session);
    let writable = writable || is_background;
    let program = if folder.is_some() { crate::omp::program_of(&app, &session) } else { "omp" };
    let member = crate::crew::of(&app, &session).map(|m| format!("crew:{}", m.id));
    let asked = crate::asked::shown_to(&app, &session);
    *app.state::<Chats>().shown.lock().unwrap() = session.clone();
    let to = app.clone();
    let (this, more) = (session.clone(), app.clone());
    let its_asks = asks.clone();
    let looked = read(&app, session, move |t, _| {
        let news = more.state::<News>();
        let is_new = news.take_in(&this, t);
        let work = t.glimpse(started);
        let (quick, quick_default) = work.said.as_deref()
            .map_or((None, false), |said| crate::presenter::quick_replies_to(&to, said));
        let (all, items) = t.conversation(since);
        let mut work = json!(work);
        crate::dock::mark_asking(&its_asks, &mut work);
        (is_new, json!({
            "version": t.version(), "all": all, "items": items, "work": work, "writable": writable,
            "quickReplies": quick, "quickDefault": quick_default, "guess": guess,
            "unread": news.places(&this, t), "away": foreground::idle() > AWAY,
            "asks": its_asks, "asked": asked, "background": is_background, "agent": t.agent(), "folder": t.cwd(), "home": if crate::pc::is_its(t.cwd()) { Some(crate::pc::RESTING.to_string()) } else { member }, "cache": crate::warm::shown(&more, &this, t.cache()),
        }))
    }).await;
    let (is_new, answer) = match looked {
        // It gets its file with its first message.
        Err(_) if is_background => return Ok(json!({
            "version": 0, "all": true, "items": [], "work": { "todos": [], "agents": [], "agents_done": 0 }, "writable": true,
            "quickReplies": null, "quickDefault": false, "unread": [], "away": false,
            "asks": asks, "background": true, "agent": program, "folder": folder,
        })),
        looked => looked?,
    };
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
    if crate::room::project_of(&session).is_some() {
        let folder = crate::icons::folder_of(app, &session).await.unwrap_or_default();
        return crate::pictures::load(folder.as_ref(), &name).ok_or_else(|| "not a picture".into());
    }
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
    if let Some(project) = crate::room::project_of(&session) {
        return crate::room::write(&app, project, &text, pictures).await;
    }
    let session = if session == crate::pc::RESTING { crate::pc::running(&app).await? } else { crate::crew::awake(&app, session).await? };
    crate::room::is_spoken_to(&app, &session);
    crate::noting::spoken_to(&app, &session);
    let (written, from) = (text.clone(), crate::news::extent(&app, &session).await);
    match crate::omp::write(&app, &session, &text, &pictures).await {
        Some(sent) => sent?,
        None => {
            let replies = app.state::<Pending>().replies.clone();
            replies.write(&session, Reply { text, pictures, ..Default::default() }).await?;
        }
    }
    if !written.starts_with('/') {
        crate::news::wrote(&app, &session, written, from);
    }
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
            let place = classify::DockPlace { monitor: String::new(), shape: DockShape::Side, right: false, y: level };
            for end in [950, 1000] {
                let height = reaching(end as f64, level * 1000.0).round() as u32;
                let top = crate::dock::beside(area, &place, PhysicalSize::new(700, height), 0).y;
                assert_eq!(top + height as i32, end, "{level}");
            }
        }
    }
}
