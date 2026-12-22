//! What an agent is doing and what was said, read from the agent's own files (`transcript`): the glimpse
//! in the dock, and the chat window (`chat.ts`), which can also write to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use server::reply::Reply;
use server::transcript::{Homes, Transcript};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::presenter::Pending;

const LABEL: &str = "chat";

/// The dock only needs the gist of what an agent said.
const SAID_CHARS: usize = 600;

#[derive(Default)]
pub struct Chats {
    /// The sessions that were looked at.
    known: Mutex<HashMap<String, Arc<Mutex<Transcript>>>>,
    /// The one in the window.
    shown: Mutex<String>,
    /// The window the user was in when it popped out.
    before: Mutex<Option<isize>>,
}

fn homes() -> Option<Homes> {
    let home = dirs::home_dir()?;
    let at = |variable: &str, usual: &str| std::env::var_os(variable).map_or_else(|| home.join(usual), PathBuf::from);
    Some(Homes { omp: at("PI_CODING_AGENT_DIR", ".omp/agent"), claude: at("CLAUDE_CONFIG_DIR", ".claude") })
}

/// Look at what `session` has done up to now.
async fn read<T: Send + 'static>(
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
    let mut glimpse = read(&app, session, move |t, _| t.glimpse(started)).await?;
    if let Some(said) = &mut glimpse.said {
        *said = said.chars().take(SAID_CHARS).collect();
    }
    Ok(json!(glimpse))
}

// ---- the window: the dock, popped out ----

/// Show the conversation of `session`. False if there is none on this PC.
pub async fn open(app: &AppHandle, session: &str) -> Result<bool, String> {
    if read(app, session.to_string(), |_, _| ()).await.is_err() {
        return Ok(false);
    }
    *app.state::<Chats>().shown.lock().unwrap() = session.to_string();
    if app.get_webview_window(LABEL).is_some() {
        let _ = app.emit_to(LABEL, "ma://chat", ());
        return Ok(true);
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
        WindowEvent::Focused(false) => {
            let _ = app.emit_to(LABEL, "ma://chat-away", ());
        }
        WindowEvent::ScaleFactorChanged { .. } => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { place(&app) }); // see `dock::create`
        }
        _ => {}
    });
    Ok(true)
}

fn place(app: &AppHandle) {
    /// With room for its shadow.
    const WIDTH: f64 = 740.0;
    const TALLEST: f64 = 960.0;
    if let Some(win) = app.get_webview_window(LABEL) {
        crate::dock::put(app, &win, |monitor| (WIDTH, TALLEST.min(monitor * 0.9)), 0.0);
    }
}

/// The page is ready to come out of the edge, over the dock. Returns how far below its middle the dock
/// is, in CSS px: near the end of the screen it can't sit level with it.
#[tauri::command]
pub fn chat_pop(app: AppHandle) -> f64 {
    let Some(win) = app.get_webview_window(LABEL) else { return 0.0 };
    if !win.is_visible().unwrap_or(false) {
        *app.state::<Chats>().before.lock().unwrap() = foreground::foreground_window_handle();
        place(&app);
    }
    let middle = |win: &WebviewWindow| Some(win.outer_position().ok()?.y as f64 + win.outer_size().ok()?.height as f64 / 2.0);
    let below = app.get_webview_window(crate::dock::LABEL)
        .and_then(|dock| Some((middle(&dock)? - middle(&win)?) / win.scale_factor().ok()?));
    let _ = win.show();
    let _ = win.set_always_on_top(true);
    let _ = win.set_focus();
    crate::dock::set_popped(&app, true);
    below.unwrap_or(0.0)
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

/// The session the window should show.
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
    read(&app, session, move |t, _| {
        let work = t.glimpse(started);
        let (quick, quick_default) = work.said.as_deref()
            .map_or((None, false), |said| crate::presenter::quick_replies_to(&to, said));
        let (all, items) = t.conversation(since);
        json!({
            "version": t.version(), "all": all, "items": items, "work": work, "writable": writable,
            "quickReplies": quick, "quickDefault": quick_default, "guess": guess,
        })
    }).await
}

/// A picture of the conversation, or a file that a message in it shows.
#[tauri::command]
pub async fn chat_picture(app: AppHandle, session: String, name: String) -> Result<tauri::ipc::Response, String> {
    let find = move |t: &mut Transcript, homes: &Homes| {
        t.picture(&name, homes).or_else(|| crate::pictures::load(t.cwd().as_ref(), &name))
    };
    read(&app, session, find).await?.map(tauri::ipc::Response::new).ok_or_else(|| "not a picture".into())
}

/// Send `text` to `session`. An error means it was NOT sent.
#[tauri::command]
pub async fn chat_write(app: AppHandle, session: String, text: String, pictures: Vec<String>) -> Result<(), String> {
    let replies = app.state::<Pending>().replies.clone();
    Ok(replies.write(&session, Reply { text, pictures }).await?)
}
