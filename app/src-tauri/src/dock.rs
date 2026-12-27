//! The dock: a strip at the edge of the screen with a mark for each agent that is running, and what it
//! is doing (`dock.ts`). Clicking one brings back its alert, even after the box was closed.
//!
//! For that, an approval or question that leaves the box unanswered is parked here instead of being
//! given up (both agents keep their own prompt open in the terminal meanwhile), and a finished
//! session's reply line stays open until the session moves on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use classify::{Classification, DockPlace, DockShape};
use protocol::{AgentStatus, Decision, Request, RequestKind, Response};
use serde_json::{json, Value};
use server::reply::OpenAlert;
use server::roster::{Agent, Change, Doing, Roster};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tokio::sync::{oneshot, Notify};

use crate::presenter::Pending;
use crate::settings_window::AppState;

pub const LABEL: &str = "dock";
/// How often to look for a full-screen window and for agents that are gone.
const TICK: Duration = Duration::from_secs(1);
/// How long after the user leaves the bubbles a box may come for what they didn't look at there.
const SNOOZE: Duration = Duration::from_secs(6);
/// The dock only needs the gist of what an agent said.
const MESSAGE_CHARS: usize = 1500;

/// An approval or question that is still open.
struct Ask {
    alert: u64,
    session: String,
    /// The one that `session` runs for itself and that asks this; empty for `session` and its sub-agents.
    run: String,
    kind: RequestKind,
    /// The step of the agent it is about, if it says.
    step: String,
    /// Nobody else can answer it, so it stays until who asks takes it back.
    patient: bool,
    about: String,
    /// All of it, for the chat: `Ask` in `ask.ts`.
    whole: Value,
    parked: Option<oneshot::Sender<Unpark>>,
    /// Takes an answer given in the chat.
    answer: Option<oneshot::Sender<Response>>,
}

/// A session that an agent runs for itself.
struct Run {
    /// The session of that agent.
    agent: String,
    /// It said last that it can't go on without an answer.
    waits: bool,
}

/// Why a parked alert is no longer parked.
#[derive(Debug, PartialEq, Eq)]
pub enum Unpark {
    Reopen,
    /// It was answered in the terminal.
    Withdraw,
}

/// The dock's size, in CSS px.
#[derive(Default)]
struct Window {
    size: (f64, f64),
    /// How long the row of bubbles is.
    long: f64,
    /// How long it is along its edge with all projects stacked, at the most: it stays far enough from the corners to grow in place.
    room: f64,
    /// How much further along its middle is now, so that its first bubble stays where it is with all of them stacked.
    shift: f64,
    /// How far it goes on at both ends, also past those of the screen: for bubbles that make room for others.
    over: f64,
}

#[derive(Default)]
pub struct Dock {
    roster: Mutex<Roster>,
    asks: Mutex<Vec<Ask>>,
    /// Keeps the reply line of finished sessions open while their box is closed.
    lines: Mutex<HashMap<String, OpenAlert>>,
    /// Sessions that an agent runs for itself, like a `codex exec`, and the session of that agent.
    run_by: Mutex<HashMap<String, Run>>,
    /// Who the user left in the box, and since when it did what the box was about: it counts until it does something else.
    ignored: Mutex<HashMap<String, u64>>,
    window: Mutex<Window>,
    creating: AtomicBool,
    /// The window the user was in before they typed a message in the dock.
    before: Mutex<Option<isize>>,
    /// The chat window is out, with the bubbles in it, so the dock isn't.
    popped: AtomicBool,
    /// The bubbles are out.
    out: AtomicBool,
    /// Counts the calls of [`dock_clicks`]: only the last one is still at work.
    clicks: AtomicU64,
    changed: Notify,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn is_on(app: &AppHandle) -> bool {
    app.state::<AppState>().config.lock().unwrap().dock
}

// ---- what the agents are doing ----

/// A session says what it is doing. True if whatever it asked was answered in its terminal.
pub fn status(app: &AppHandle, mut status: AgentStatus) -> bool {
    if !status.project_dir.is_empty() {
        status.project = crate::labels::of(Path::new(&status.project_dir));
    }
    let dock = app.state::<Dock>();
    let session = status.session_id.clone();
    // Others that are opened but not used yet have no bubble.
    if status.state == protocol::AgentState::Idle && crate::omp::has_moved(&session) {
        add(app, &session, &status.project, status.pid);
    }
    let change = dock.roster.lock().unwrap()
        .status(status, now(), |pid| foreground::process_started(pid).unwrap_or(0));
    if change == Change::None {
        return false;
    }
    if !dock.roster.lock().unwrap().get(&session).is_some_and(|a| a.doing == Doing::Done) {
        dock.lines.lock().unwrap().remove(&session);
    }
    if change == Change::Answered {
        dock.withdraw(&session, |_| true);
    }
    changed(app);
    change == Change::Answered
}

/// List `session`, which was started in the background.
pub fn add(app: &AppHandle, session: &str, project: &str, pid: u32) {
    let started = foreground::process_started(pid).unwrap_or(0);
    if app.state::<Dock>().roster.lock().unwrap().add(session, project, pid, started, now()) {
        changed(app);
    }
}

/// Take the bubble of `session` away, or bring it back.
pub fn hide(app: &AppHandle, session: &str, hidden: bool) {
    if app.state::<Dock>().roster.lock().unwrap().hide(session, hidden) {
        changed(app);
    }
}

#[tauri::command]
pub fn dock_hide(app: AppHandle, session: String) {
    if crate::pc::put_away(&app, &session) {
        return;
    }
    if let Some(m) = crate::crew::of(&app, &session) {
        tauri::async_runtime::spawn(crate::crew::crew_rest(app, m.id, true));
        return;
    }
    hide(&app, &session, true);
}

/// End `session`, wherever it runs. It stays in the history. `for_good`: the user doesn't go on with it, so an agent that stays
/// first notes what its next chat has to know. Not one that is busy: ending that is to stop it.
#[tauri::command]
pub async fn session_end(app: AppHandle, session: String, for_good: Option<bool>) -> Result<(), String> {
    if for_good == Some(true) && is_idle(&app, &session) {
        let _ = crate::noting::save_notes(app.clone(), session.clone()).await;
    }
    close(&app, &session).await?;
    crate::crew::ended(&app, &session);
    Ok(())
}

pub async fn close(app: &AppHandle, session: &str) -> Result<(), String> {
    /// How long it may take to close by itself, and then to be gone.
    const ASKED: Duration = Duration::from_secs(8);
    const FORCED: Duration = Duration::from_secs(5);
    if crate::omp::has(app, session) {
        return crate::omp::end(app, session).await;
    }
    let gone = |within: Duration| {
        async move {
            let gone = async {
                while is_listed(app, session) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            };
            tokio::time::timeout(within, gone).await.is_ok()
        }
    };
    let asked = app.state::<Pending>().replies.end(session);
    if asked && gone(ASKED).await {
        return Ok(());
    }
    // It is busy, or its add-on is older, or it is Claude Code, which can't be asked.
    let Some((pid, started)) = app.state::<Dock>().roster.lock().unwrap().get(session).map(|a| (a.pid, a.started)) else { return Ok(()) };
    if started == 0 || foreground::process_started(pid) != Some(started) {
        return Err("Close it in its terminal.".into());
    }
    let mut kill = tokio::process::Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(crate::omp::CREATE_NO_WINDOW);
    kill.output().await.map_err(|e| e.to_string())?;
    if gone(FORCED).await { Ok(()) } else { Err("It doesn't want to stop.".into()) }
}

/// A session finished its turn with notification `req`.
pub fn finished(app: &AppHandle, req: &Request) {
    let dock = app.state::<Dock>();
    if !dock.roster.lock().unwrap().finished(req, now()) {
        return;
    }
    if is_on(app) {
        let line = app.state::<Pending>().replies.alert(&req.session_id);
        dock.lines.lock().unwrap().insert(req.session_id.clone(), line);
    }
    changed(app);
}

/// The box for what `session` does now came up, and the user left it.
pub fn ignored(app: &AppHandle, session: &str) {
    let dock = app.state::<Dock>();
    {
        let roster = dock.roster.lock().unwrap();
        let mut ignored = dock.ignored.lock().unwrap();
        ignored.retain(|other, _| roster.get(other).is_some());
        let Some(agent) = roster.get(session) else { return };
        ignored.insert(session.into(), agent.since);
    }
    changed(app);
}

/// The user closed what a session said last.
pub fn seen(app: &AppHandle, session: &str) {
    if app.state::<Dock>().roster.lock().unwrap().seen(session) {
        changed(app);
    }
}

/// The user prompted a session, or answered its question, somewhere else.
pub fn prompted(app: &AppHandle, session: &str) {
    let dock = app.state::<Dock>();
    dock.lines.lock().unwrap().remove(session);
    dock.withdraw(session, |kind| kind == RequestKind::Question);
}

/// Lists an approval or question for as long as it exists.
pub struct Asking {
    app: AppHandle,
    alert: u64,
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.app.state::<Dock>().asks.lock().unwrap().retain(|a| a.alert != self.alert);
        changed(&self.app);
    }
}

/// List `req`. The receiver gets the answer if the user gives it in the chat.
pub fn ask(app: &AppHandle, alert: u64, req: &Request, class: &Classification) -> (Asking, oneshot::Receiver<Response>) {
    hide(app, &req.session_id, false); // it can't go on without the user
    let (answer, answered) = oneshot::channel();
    let about = match req.kind {
        RequestKind::Question => req.questions.first().map_or(req.summary.as_str(), |q| &q.question),
        _ if req.detail.is_empty() => &req.summary,
        _ => &req.detail,
    };
    let about = if req.helper.is_empty() { about.to_string() } else { format!("{} (a helper) asks: {about}", req.helper) };
    // The cards say what a new chat would run in.
    let mut hire = req.hire.clone();
    for one in hire.iter_mut().flat_map(|h| &mut h.team) {
        one.runs = crate::omp::like(app, &req.session_id, &one.runs);
    }
    let start = req.start.clone().map(|mut s| {
        s.runs = crate::omp::like(app, &req.session_id, &s.runs);
        s
    });
    let whole = json!({
        "alert": alert, "kind": req.kind, "helper": req.helper, "tool": req.tool, "summary": req.summary, "detail": req.detail,
        "diff": req.diff, "plan": req.plan, "yes": req.yes, "canRefuse": req.can_refuse, "questions": req.questions, "dangerous": class.dangerous, "reasons": class.reasons, "forSession": req.for_session, "takesReason": req.takes_reason, "hire": hire, "start": start,
    });
    app.state::<Dock>().asks.lock().unwrap().push(Ask {
        alert, session: req.session_id.clone(), run: run_by(app, &req.agent_id).map(|_| req.agent_id.clone()).unwrap_or_default(), kind: req.kind, step: req.step.clone(), patient: req.patient, about: about.chars().take(200).collect(), whole,
        parked: None, answer: Some(answer),
    });
    changed(app);
    (Asking { app: app.clone(), alert }, answered)
}

/// Resolves once the user is busy at the terminal of `session`, rather than with the bubbles.
pub async fn at_terminal(app: &AppHandle, session: &str) {
    const LOOK: Duration = Duration::from_millis(500);
    /// Long enough to only pass it on the way to the bubbles.
    const STAYS: Duration = Duration::from_secs(4);
    let mut busy = Duration::ZERO;
    while busy < STAYS {
        tokio::time::sleep(LOOK).await;
        if is_open(app) || foreground::idle() > LOOK * 2 {
            continue;
        }
        let pid = app.state::<Dock>().roster.lock().unwrap().get(session).map_or(0, |a| a.pid);
        busy = if foreground::is_at_terminal_of(pid) { busy + LOOK } else { Duration::ZERO };
    }
}

/// The agent asks this in its terminal now: keep showing it, without a way to answer, until that is done.
pub fn leave_to_terminal(asking: Asking, session: String) {
    /// How long the agent may take to say that it waits.
    const BEGINS: Duration = Duration::from_secs(3);
    const LOOK: Duration = Duration::from_millis(250);
    if let Some(ask) = asking.app.state::<Dock>().asks.lock().unwrap().iter_mut().find(|a| a.alert == asking.alert) {
        ask.whole["inTerminal"] = json!(true);
    }
    tauri::async_runtime::spawn(async move {
        let waits = || asking.app.state::<Dock>().roster.lock().unwrap().get(&session).is_some_and(|a| a.doing == Doing::Asking);
        let begins = async { while !waits() { tokio::time::sleep(LOOK).await } };
        if tokio::time::timeout(BEGINS, begins).await.is_ok() {
            while waits() {
                tokio::time::sleep(LOOK).await;
            }
        }
    });
}

/// What `session` asks the user, oldest first.
pub fn asked(app: &AppHandle, session: &str) -> Vec<Value> {
    app.state::<Dock>().asks.lock().unwrap().iter().filter(|a| a.session == session).map(|a| a.whole.clone()).collect()
}

/// Mark the helpers in `work`, a `Glimpse`, that wait for the user with one of `asks`.
pub fn mark_asking(asks: &[Value], work: &mut Value) {
    for helper in work["agents"].as_array_mut().into_iter().flatten() {
        helper["asks"] = json!(asks.iter().any(|ask| ask["helper"] == helper["name"]));
    }
}

/// Whether the approval that `session` needs for `step` is listed. An older add-on doesn't say which one its approval is for.
pub fn asks_approval(app: &AppHandle, session: &str, step: &str) -> bool {
    app.state::<Dock>().asks.lock().unwrap().iter()
        .any(|a| a.session == session && a.kind == RequestKind::Approval && (a.step == step || a.step.is_empty()))
}

/// The user answered `alert` in the chat.
#[tauri::command]
pub fn chat_answer(app: AppHandle, alert: u64, decision: Decision, answers: Vec<String>) -> Result<(), String> {
    let answer = app.state::<Dock>().asks.lock().unwrap().iter_mut().find(|a| a.alert == alert).and_then(|a| a.answer.take());
    answer.and_then(|tx| tx.send(Response { decision, answers }).ok()).ok_or_else(|| "That was already answered.".into())
}

/// Alert `alert` left the box without an answer: wait until the user wants it back. `None` when the
/// dock can't offer that.
pub async fn park(app: &AppHandle, alert: u64) -> Option<Unpark> {
    if !is_on(app) {
        return None;
    }
    let back = {
        let dock = app.state::<Dock>();
        let mut asks = dock.asks.lock().unwrap();
        let ask = asks.iter_mut().find(|a| a.alert == alert)?;
        dock.roster.lock().unwrap().get(&ask.session)?;
        let (tx, rx) = oneshot::channel();
        ask.parked = Some(tx);
        rx
    };
    back.await.ok()
}

impl Dock {
    fn withdraw(&self, session: &str, which: impl Fn(RequestKind) -> bool) {
        let asks = |a: &&mut Ask| if a.run.is_empty() { a.session == session } else { a.run == session };
        for ask in self.asks.lock().unwrap().iter_mut().filter(asks).filter(|a| !a.patient && which(a.kind)) {
            if let Some(tx) = ask.parked.take() {
                let _ = tx.send(Unpark::Withdraw);
            }
        }
    }

    /// The oldest parked alert of `session`.
    fn unpark(&self, session: &str) -> bool {
        self.asks.lock().unwrap().iter_mut()
            .filter(|a| a.session == session)
            .find_map(|a| a.parked.take())
            .is_some_and(|tx| tx.send(Unpark::Reopen).is_ok())
    }
}

// ---- no boxes while the user looks at the bubbles ----

/// The page has its bubbles out, or tucked them away.
#[tauri::command]
pub fn dock_out(app: AppHandle, out: bool) {
    app.state::<Dock>().out.store(out, Ordering::Relaxed);
}

pub fn is_popped(app: &AppHandle) -> bool {
    app.state::<Dock>().popped.load(Ordering::Relaxed)
}

/// The user has the bubbles or the chat in front of them.
pub fn is_open(app: &AppHandle) -> bool {
    is_popped(app) || app.state::<Dock>().out.load(Ordering::Relaxed)
}

/// Wait until they are gone, and don't come right back.
pub async fn closed(app: &AppHandle) {
    let mut since = None;
    loop {
        if is_open(app) {
            since = None;
        } else if since.get_or_insert_with(std::time::Instant::now).elapsed() >= SNOOZE {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// What `session` just finished with shows on its bubble. True once the user has left the bubbles without
/// looking at it; false as soon as it needs no box any more.
pub async fn is_unseen_later(app: &AppHandle, session: &str) -> bool {
    if app.state::<Dock>().roster.lock().unwrap().get(session).is_some_and(|a| a.hidden) {
        return true;
    }
    let finished = || app.state::<Dock>().roster.lock().unwrap().get(session)
        .filter(|a| a.doing == Doing::Done && !a.seen).map(|a| a.since);
    let Some(this) = finished() else { return false };
    let moved_on = async {
        while finished() == Some(this) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::select! {
        () = moved_on => false,
        () = closed(app) => {
            let was_read = app.state::<crate::news::News>().has_read(session);
            if was_read {
                seen(app, session);
            }
            !was_read
        }
    }
}

// ---- the window ----

/// Something the dock shows is different.
pub fn changed(app: &AppHandle) {
    save(app);
    app.state::<Dock>().changed.notify_one();
    let _ = app.emit("ma://dock", ());
}

/// The dock was switched on or off, or looks different.
pub fn settings_changed(app: &AppHandle) {
    if !is_on(app) {
        let dock = app.state::<Dock>();
        dock.lines.lock().unwrap().clear();
        dock.withdraw_all();
    }
    changed(app);
}

/// When the process of `session` started.
pub fn started(app: &AppHandle, session: &str) -> SystemTime {
    /// 1970 in Windows' time, which counts tenths of microseconds from 1601.
    const UNIX: u64 = 116_444_736_000_000_000;
    let started = app.state::<Dock>().roster.lock().unwrap().get(session).map_or(0, |a| a.started);
    UNIX_EPOCH + Duration::from_micros(started.saturating_sub(UNIX) / 10)
}

/// The running sessions, while the dock is on.
pub fn listed(app: &AppHandle) -> Vec<String> {
    if !is_on(app) {
        return Vec::new();
    }
    app.state::<Dock>().roster.lock().unwrap().agents.iter().map(|a| a.session.clone()).collect()
}

/// Show a `message` that `session` just said: `pop` in `dock.ts`.
pub fn pop(app: &AppHandle, session: &str, message: Value) {
    let dock = app.state::<Dock>();
    let is_done = dock.roster.lock().unwrap().get(session).is_none_or(|a| a.doing == Doing::Done); // then the box shows it
    if !is_done && !dock.popped.load(Ordering::Relaxed) {
        let _ = app.emit_to(LABEL, "ma://pop", json!({ "session": session, "message": message }));
    }
}

/// Since when `session` has nothing to do and nothing to tell, in ms since 1970; `None` when it does.
pub fn rests(app: &AppHandle, session: &str) -> Option<u64> {
    let dock = app.state::<Dock>();
    let is_asking = dock.asks.lock().unwrap().iter().any(|a| a.session == session);
    let since = dock.roster.lock().unwrap().get(session)
        .filter(|a| a.doing == Doing::Stopped || a.doing == Doing::Done && a.seen).map(|a| a.since);
    since.filter(|_| !is_asking && app.state::<crate::news::News>().count(session) == 0)
}

/// When `session` finished what the user hasn't seen yet.
pub fn finished_at(app: &AppHandle, session: &str) -> Option<u64> {
    app.state::<Dock>().roster.lock().unwrap().get(session).filter(|a| a.doing == Doing::Done && !a.seen).map(|a| a.since)
}

pub fn is_listed(app: &AppHandle, session: &str) -> bool {
    app.state::<Dock>().roster.lock().unwrap().get(session).is_some()
}

impl Dock {
    fn withdraw_all(&self) {
        for ask in self.asks.lock().unwrap().iter_mut() {
            ask.parked = None; // dropping the sender leaves it to the terminal
        }
    }
}

/// `Place` in `dock-ui.ts`.
fn shown(place: &DockPlace) -> Value {
    json!({ "shape": place.shape, "right": place.right, "low": place.y >= 0.5 })
}

#[tauri::command]
pub fn dock_state(app: AppHandle) -> Value {
    let (dock, news) = (app.state::<Dock>(), app.state::<crate::news::News>());
    let asks = dock.asks.lock().unwrap();
    let ignored = dock.ignored.lock().unwrap().clone();
    let mut agents: Vec<Value> = dock.roster.lock().unwrap().agents.iter().filter(|a| !a.hidden).map(|a| {
        let ask = asks.iter().find(|ask| ask.session == a.session);
        let said = a.turn.as_ref().map(|t| t.last_message.chars().take(MESSAGE_CHARS).collect::<String>());
        json!({
            "session": a.session,
            "project": a.project,
            "title": a.title,
            "doing": if ask.is_some() { Doing::Asking } else { a.doing },
            "since": a.since,
            "seen": a.seen,
            "ignored": ignored.get(&a.session) == Some(&a.since),
            "message": said,
            "about": ask.map(|a| &a.about),
            "unread": news.count(&a.session),
            "background": crate::omp::has(&app, &a.session),
        })
    }).collect();
    drop(asks);
    crate::crew::add_to(&app, &mut agents);
    crate::pc::put_first(&app, &mut agents);
    crate::looks::add_to(&app, &mut agents);
    let st = app.state::<AppState>();
    let cfg = st.config.lock().unwrap();
    json!({
        "agents": agents,
        "place": cfg.dock_place.as_ref().map(shown),
        "theme": cfg.theme,
        "textScale": cfg.text_scale,
        "bubbleScale": cfg.bubble_scale,
        "buttonScale": cfg.button_scale,
        "voice": crate::voice::is_on(&cfg),
        "reduceMotion": cfg.reduce_motion,
        "unfolded": cfg.dock_unfolded,
        "ownFaces": cfg.own_faces,
        "names": cfg.bubble_names,
        "halves": cfg.dock_halves,
        "halfShows": [cfg.half_first, cfg.half_second],
        "curves": cfg.curves,
        "update": st.update.lock().unwrap().as_ref().map(|u| &u.version),
    })
}

#[tauri::command]
pub fn shift_held() -> bool {
    foreground::shift_held()
}

/// The page is `width` by `height` CSS px now, with `over` more at both ends. The rest is as in [`Window`].
/// Returns how far it reaches from its middle to either side on the screen.
#[tauri::command]
pub fn dock_fit(app: AppHandle, width: f64, height: f64, long: f64, room: f64, shift: f64, over: f64) -> Option<(f64, f64)> {
    {
        let dock = app.state::<Dock>();
        let mut window = dock.window.lock().unwrap();
        *window = Window { size: (width, height), long, room, shift, over };
    }
    let ends = place(&app);
    refresh_visibility(&app);
    if app.state::<Dock>().popped.load(Ordering::Relaxed) {
        crate::chat::level_with_dock(&app);
    }
    ends
}

/// How near a corner the mouse has to be for the dock to go in it, in CSS px.
const CORNER_PX: f64 = 130.0;

/// The user is dragging the dock, and holds it `off` CSS px from its middle: move it to the edge or corner
/// nearest to the mouse. Returns the new place.
#[tauri::command]
pub fn dock_drag(app: AppHandle, off: f64) -> Option<Value> {
    let cursor = app.cursor_position().ok()?;
    let monitor = crate::monitor_at(&app, Some(cursor))?;
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let whole = (area.size.width as f64, area.size.height as f64);
    let at = (cursor.x - area.position.x as f64, cursor.y - area.position.y as f64);
    let (shape, right, y) = nearest(whole, at, off * scale, CORNER_PX * scale);
    let place = DockPlace { monitor: monitor.name().cloned().unwrap_or_default(), shape, right, y };
    let now = shown(&place);
    app.state::<AppState>().config.lock().unwrap().dock_place = Some(place);
    self::place(&app);
    Some(now)
}

/// They let go: remember where.
#[tauri::command]
pub fn dock_drop(app: AppHandle) {
    crate::settings_window::persist(&app.state::<AppState>().config.lock().unwrap());
    let _ = app.emit("ma://dock", ());
}

/// The edge or corner of an area of size `whole` that the dock belongs to when the mouse is `at`.
fn nearest(whole: (f64, f64), at: (f64, f64), off: f64, corner: f64) -> (DockShape, bool, f64) {
    let (right, low) = (at.0 > whole.0 / 2.0, at.1 > whole.1 / 2.0);
    let across = if right { whole.0 - at.0 } else { at.0 };
    let down = if low { whole.1 - at.1 } else { at.1 };
    let along = |at: f64, whole: f64| ((at - off) / whole).clamp(0.0, 1.0);
    if across < corner && down < corner {
        (DockShape::Corner, right, if low { 1.0 } else { 0.0 })
    } else if across <= down {
        (DockShape::Side, right, along(at.1, whole.1))
    } else {
        (if low { DockShape::Bottom } else { DockShape::Top }, false, along(at.0, whole.0))
    }
}

/// Where the dock goes: the monitor and edge the user chose, else the left of the main one.
pub fn home(app: &AppHandle) -> Option<(tauri::Monitor, DockPlace)> {
    let place = app.state::<AppState>().config.lock().unwrap().dock_place.clone();
    let chosen = place.and_then(|place| {
        let monitor = app.available_monitors().ok()?.into_iter().find(|m| m.name() == Some(&place.monitor))?;
        Some((monitor, place))
    });
    chosen.or_else(|| {
        let place = DockPlace { monitor: String::new(), shape: DockShape::Side, right: false, y: 0.5 };
        Some((app.primary_monitor().ok()??, place))
    })
}

/// The middle of what is at `y` along an edge of length `whole`, where one of `longest` also fits.
fn middle(whole: u32, y: f64, longest: u32) -> i32 {
    let half = longest.min(whole) as i32 / 2;
    ((whole as f64 * y) as i32).clamp(half, whole as i32 - half)
}

/// Where the row of bubbles has its middle: `shift` from where it would be, as far as one of `long` is on the screen.
fn shifted(middle: i32, shift: i32, long: u32, whole: u32) -> i32 {
    let half = long.min(whole) as i32 / 2;
    (middle + shift).clamp(half, whole as i32 - half)
}

/// By how much that is, in CSS px.
pub fn shift(app: &AppHandle) -> f64 {
    app.state::<Dock>().window.lock().unwrap().shift
}

/// The top left corner of a `size` window at `place` in `area`. One of `longest` along that edge also fits
/// around the same middle.
pub fn beside(area: (PhysicalPosition<i32>, PhysicalSize<u32>), place: &DockPlace, size: PhysicalSize<u32>, longest: u32) -> PhysicalPosition<i32> {
    let (at, whole) = area;
    let along = |size: u32, whole: u32| (middle(whole, place.y, longest.max(size)) - size as i32 / 2).max(0);
    let side = if place.right { whole.width as i32 - size.width as i32 } else { 0 };
    let lowest = whole.height as i32 - size.height as i32;
    let (x, y) = match place.shape {
        DockShape::Side => (side, along(size.height, whole.height)),
        DockShape::Top => (along(size.width, whole.width), 0),
        DockShape::Bottom => (along(size.width, whole.width), lowest),
        DockShape::Corner => (side, if place.y < 0.5 { 0 } else { lowest }),
    };
    PhysicalPosition::new(at.x + x, at.y + y)
}

fn place(app: &AppHandle) -> Option<(f64, f64)> {
    let ((width, height), long, room, shift, over) = {
        let dock = app.state::<Dock>();
        let window = dock.window.lock().unwrap();
        (window.size, window.long, window.room, window.shift, window.over)
    };
    let win = app.get_webview_window(LABEL)?;
    let (monitor, place) = home(app)?;
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let px = |css: f64| (css * scale).ceil() as u32;
    let mut size = PhysicalSize::new(px(width), px(height));
    let mut at = beside((area.position, area.size), &place, size, 0);
    let along = |size: u32, whole: u32| {
        let size = size + 2 * px(over);
        (shifted(middle(whole, place.y, px(room)), (shift * scale).round() as i32, px(long), whole) - size as i32 / 2, size)
    };
    let (from, whole) = match place.shape {
        DockShape::Corner => (at.y - area.position.y, area.size.height),
        DockShape::Top | DockShape::Bottom => {
            let from;
            (from, size.width) = along(size.width, area.size.width);
            at.x = area.position.x + from;
            (from, area.size.width)
        }
        DockShape::Side => {
            let from;
            (from, size.height) = along(size.height, area.size.height);
            at.y = area.position.y + from;
            (from, area.size.height)
        }
    };
    let long = if matches!(place.shape, DockShape::Top | DockShape::Bottom) { size.width } else { size.height };
    let _ = win.set_position(at); // first: a new monitor can resize it
    let _ = win.set_size(size);
    let (before, after) = on_screen(from as f64, long as f64, whole as f64);
    Some((before / scale, after / scale))
}

/// How much of a window `long` that begins at `from` is on a screen of size `whole`, before and after its middle.
fn on_screen(from: f64, long: f64, whole: f64) -> (f64, f64) {
    let middle = from + long / 2.0;
    (middle.min(long / 2.0), (whole - middle).min(long / 2.0))
}

/// Where a window belongs that sits where the dock does. `size` gets that of the monitor; all in CSS px.
pub fn spot(app: &AppHandle, size: impl Fn((f64, f64)) -> (f64, f64), room: f64) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    let (monitor, place) = home(app)?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (width, height) = size((area.size.width as f64 / scale, area.size.height as f64 / scale));
    let size = PhysicalSize::new((width * scale).ceil() as u32, (height * scale).ceil() as u32);
    Some((beside((area.position, area.size), &place, size, (room * scale) as u32), size))
}

/// Put `win` in its [`spot`].
pub fn put(app: &AppHandle, win: &WebviewWindow, size: impl Fn((f64, f64)) -> (f64, f64), room: f64) {
    let Some((at, size)) = spot(app, size, room) else { return };
    let _ = win.set_position(at); // first: a new monitor can resize it
    let _ = win.set_size(size);
}

/// The chat window takes the place of the dock, or gives it back.
pub fn set_popped(app: &AppHandle, popped: bool) {
    app.state::<Dock>().popped.store(popped, Ordering::Relaxed);
    refresh_visibility(app);
    let _ = app.emit_to(LABEL, "ma://popped", popped);
    if popped {
        let _ = app.emit_to(LABEL, "ma://tuck", ()); // out of sight, for when it comes back
    }
}

fn refresh_visibility(app: &AppHandle) {
    let dock = app.state::<Dock>();
    let wanted = is_on(app) && !dock.popped.load(Ordering::Relaxed);
    let Some(win) = app.get_webview_window(LABEL) else {
        if wanted && !dock.creating.swap(true, Ordering::Relaxed) {
            create(app);
            dock.creating.store(false, Ordering::Relaxed);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::chat::make(&app).await {
                    crate::boxlog::log(&format!("chat: no window: {e}"));
                }
            });
        }
        return;
    };
    let sized = dock.window.lock().unwrap().size.1 > 0.0; // the page has drawn it
    let covered = || home(app).is_some_and(|(m, ..)| {
        let (p, s) = (m.position(), m.size());
        // Over a video it is welcome. In a game it would catch the mouse at the edge.
        foreground::fullscreen_at(p.x + s.width as i32 / 2, p.y + s.height as i32 / 2)
            && !foreground::current_foreground().is_some_and(|app| foreground::is_video_app(&app.process_name))
    });
    let show = wanted && sized && !covered();
    if show == win.is_visible().unwrap_or(false) {
        return;
    }
    if show {
        place(app);
        let _ = win.show();
        let _ = win.set_always_on_top(true);
    } else {
        let _ = win.hide();
    }
}

fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("dock.html".into()))
        .title("Agents")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false) // clicking it must not take you out of what you are doing
        .visible(false)
        .build();
    let win = match built {
        Ok(win) => win,
        Err(e) => return crate::boxlog::log(&format!("dock: no window: {e}")),
    };
    crate::spelling::watch(&win);
    // Moved to a monitor with another scale, Windows resizes it after we did. Size it again once that's done.
    let app = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::ScaleFactorChanged { .. } => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { place(&app) });
        }
        WindowEvent::Focused(false) => {
            let _ = app.emit_to(LABEL, "ma://dock-away", ());
        }
        _ => {}
    });
}

/// It finished or was stopped, and the user is next.
pub fn is_idle(app: &AppHandle, session: &str) -> bool {
    app.state::<Dock>().roster.lock().unwrap().get(session).is_some_and(|a| matches!(a.doing, Doing::Done | Doing::Stopped))
}

pub fn project_of(app: &AppHandle, session: &str) -> Option<String> {
    app.state::<Dock>().roster.lock().unwrap().get(session).map(|a| a.project.clone())
}

/// The agent that runs in one of these processes, the first that is one.
pub fn in_process(app: &AppHandle, pids: &[u32]) -> Option<String> {
    let dock = app.state::<Dock>();
    let roster = dock.roster.lock().unwrap();
    pids.iter().find_map(|pid| roster.agents.iter().find(|a| a.pid == *pid)).map(|a| a.session.clone())
}

/// The session of the agent that runs `session` for itself, as far as we know.
pub fn run_by(app: &AppHandle, session: &str) -> Option<String> {
    let agent = app.state::<Dock>().run_by.lock().unwrap().get(session)?.agent.clone();
    is_listed(app, &agent).then_some(agent)
}

/// One that an agent runs for itself says whether it `waits` for an answer. Once it doesn't, somebody gave it in its terminal.
pub fn run_waits(app: &AppHandle, session: &str, waits: bool) {
    let dock = app.state::<Dock>();
    let before = dock.run_by.lock().unwrap().get_mut(session).is_some_and(|run| std::mem::replace(&mut run.waits, waits));
    if before && !waits {
        dock.withdraw(session, |_| true);
    }
}

/// The same for one that says something. `above`: the processes that may have started it.
pub fn who_runs(app: &AppHandle, session: &str, above: impl FnOnce() -> Vec<u32>) -> Option<String> {
    if session.is_empty() || is_listed(app, session) {
        return None;
    }
    run_by(app, session).or_else(|| {
        let agent = in_process(app, &above())?;
        let dock = app.state::<Dock>();
        let mut all = dock.run_by.lock().unwrap();
        let roster = dock.roster.lock().unwrap();
        all.retain(|_, run| roster.get(&run.agent).is_some());
        all.insert(session.into(), Run { agent: agent.clone(), waits: false });
        Some(agent)
    })
}

/// The session, title and state of each agent in `project` that has a bubble.
pub fn of_project(app: &AppHandle, project: &str) -> Vec<(String, String, Doing)> {
    app.state::<Dock>().roster.lock().unwrap().agents.iter()
        .filter(|a| a.project == project && !a.hidden).map(|a| (a.session.clone(), a.title.clone(), a.doing)).collect()
}

/// An agent that is busy in `project`.
pub fn working_on(app: &AppHandle, project: &str) -> Option<String> {
    app.state::<Dock>().roster.lock().unwrap().agents.iter()
        .find(|a| a.project == project && a.doing == Doing::Working).map(|a| a.session.clone())
}

/// The project and process of each agent.
pub fn processes(app: &AppHandle) -> Vec<(String, u32)> {
    app.state::<Dock>().roster.lock().unwrap().agents.iter().filter(|a| a.pid != 0).map(|a| (a.project.clone(), a.pid)).collect()
}

/// Keep the dock up to date for as long as the app runs. Sleeps while it is switched off.
pub async fn run(app: AppHandle) {
    load(&app);
    // A window made while the app is still starting up deadlocks with it.
    app.state::<Pending>().wait_for_page().await;
    loop {
        let dock = app.state::<Dock>();
        let listed: Vec<(String, u32, u64)> = dock.roster.lock().unwrap().agents.iter()
            .map(|a| (a.session.clone(), a.pid, a.started)).collect();
        // A crash or a closed terminal says no goodbye.
        let gone: Vec<&String> = listed.iter()
            .filter(|(_, pid, started)| *started != 0 && foreground::process_started(*pid) != Some(*started))
            .map(|(session, ..)| session).collect();
        if !gone.is_empty() {
            dock.roster.lock().unwrap().agents.retain(|a| !gone.contains(&&a.session));
            dock.lines.lock().unwrap().retain(|session, _| !gone.contains(&session));
            changed(&app);
        }
        refresh_visibility(&app);
        if is_on(&app) || listed.len() > gone.len() {
            let _ = tokio::time::timeout(TICK, dock.changed.notified()).await;
        } else {
            dock.changed.notified().await;
        }
    }
}

// ---- across a restart of this app ----

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("agents.json"))
}

fn save(app: &AppHandle) {
    if let Some((file, json)) = file().zip(serde_json::to_vec(&app.state::<Dock>().roster.lock().unwrap().agents).ok()) {
        let _ = crate::store::replace(&file, json);
    }
}

fn load(app: &AppHandle) {
    let saved: Vec<Agent> = file().and_then(|f| std::fs::read(f).ok())
        .and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
    let dock = app.state::<Dock>();
    let mut roster = dock.roster.lock().unwrap();
    for agent in saved {
        // Only while we can tell that it is still the same process.
        if agent.started != 0 && roster.get(&agent.session).is_none() {
            roster.agents.push(agent);
        }
    }
}

/// The user types a message in the dock, for which it needs the keyboard, or is done with that.
/// `refocus`: they go back to the window they came from.
#[tauri::command]
pub fn dock_type(app: AppHandle, on: bool, refocus: bool) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let dock = app.state::<Dock>();
    let mut before = dock.before.lock().unwrap();
    if on {
        if before.is_none() {
            *before = foreground::foreground_window_handle();
        }
        let _ = win.set_focusable(true);
        let _ = win.set_focus();
        return;
    }
    let _ = win.set_focusable(false);
    if let Some(window) = before.take().filter(|_| refocus) {
        foreground::focus_window(window);
    }
}

/// While the dock only shows a bit of itself, clicks go through the rest of its window. `only` is where it
/// takes them, in CSS px; `None`: everywhere, as usual. With `feels`, the page hears where the mouse is while that is near.
#[tauri::command]
pub fn dock_clicks(app: AppHandle, only: Option<Vec<crate::viewer::Rect>>, feels: bool) {
    const LOOK: Duration = Duration::from_millis(40);
    const LOOK_NEAR: Duration = Duration::from_millis(16);
    /// In CSS px from the window.
    const NEAR: f64 = 90.0;
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let turn = app.state::<Dock>().clicks.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(areas) = only else {
        let _ = win.set_ignore_cursor_events(false);
        return;
    };
    // Where the mouse is in the window, and whether that is near it.
    let find = {
        let win = win.clone();
        move |cursor: (i32, i32)| {
            let (Ok(at), Ok(size), Ok(scale)) = (win.outer_position(), win.outer_size(), win.scale_factor()) else { return None };
            let (x, y) = ((cursor.0 - at.x) as f64 / scale, (cursor.1 - at.y) as f64 / scale);
            let (width, height) = (size.width as f64 / scale, size.height as f64 / scale);
            Some(((x, y), (-NEAR..width + NEAR).contains(&x) && (-NEAR..height + NEAR).contains(&y)))
        }
    };
    let is_on = {
        let areas = areas.clone();
        move |(x, y): (f64, f64)| areas.iter().any(|a| a.holds(x, y))
    };
    let mut cursor = foreground::cursor_position();
    let found = cursor.and_then(&find);
    let mut inside = found.is_some_and(|(at, _)| is_on(at));
    let mut was_near = feels && found.is_some_and(|(_, is_near)| is_near);
    if feels && !was_near {
        let _ = app.emit_to(LABEL, "ma://near", Value::Null);
    }
    let _ = win.set_ignore_cursor_events(!inside);
    if feels && inside {
        foreground::nudge_mouse(); // what the mouse pulled out may have come under it
    }
    if areas.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut looks = 0u32;
        loop {
            tokio::time::sleep(if was_near { LOOK_NEAR } else { LOOK }).await;
            if app.state::<Dock>().clicks.load(Ordering::Relaxed) != turn {
                return;
            }
            let now = foreground::cursor_position();
            looks = looks.wrapping_add(1);
            if now == cursor && looks % 8 != 0 { // now and then anyway: the window can have moved instead
                continue;
            }
            cursor = now;
            let Some((at, is_near)) = cursor.and_then(&find) else { continue };
            if feels && (is_near || was_near) {
                let _ = app.emit_to(LABEL, "ma://near", is_near.then_some(at));
            }
            was_near = feels && is_near;
            if inside == is_on(at) {
                continue;
            }
            inside = !inside;
            // On the main thread, like the commands, so that a newer one always has the last word.
            let (dock, window) = (app.clone(), win.clone());
            let _ = app.run_on_main_thread(move || {
                if dock.state::<Dock>().clicks.load(Ordering::Relaxed) == turn {
                    let _ = window.set_ignore_cursor_events(!inside);
                    if inside {
                        foreground::nudge_mouse(); // or a mouse that rests at the edge by now goes unnoticed
                    }
                }
            });
        }
    });
}

// ---- clicking an agent ----

/// Show the conversation of `session`, with what it asks the user, or else its box, or else its terminal.
#[tauri::command]
pub async fn dock_open(app: AppHandle, session: String) -> Result<(), String> {
    let member = crate::crew::of(&app, &session);
    if session == crate::pc::RESTING || member.as_ref().is_some_and(|m| m.session() == session && m.chat.is_none()) {
        if let Some(m) = member.filter(|m| m.resting) {
            crate::crew::crew_rest(app.clone(), m.id, false).await?;
        }
        return crate::chat::chat_home(app, session).await; // a new chat
    }
    if let Some(m) = member.filter(|m| m.resting && m.chat.as_ref() == Some(&session)) {
        crate::crew::crew_rest(app.clone(), m.id, false).await?;
    }
    if crate::chat::open(&app, &session).await? {
        seen(&app, &session);
        return Ok(());
    }
    let pending = app.state::<Pending>();
    let dock = app.state::<Dock>();
    if dock.asks.lock().unwrap().iter().any(|a| a.session == session) {
        if !pending.is_about(&session) {
            pending.queue.prefer(&session);
            dock.unpark(&session);
        }
        return Ok(());
    }
    dock_terminal(app.clone(), session)
}

/// Bring the terminal that `session` runs in to the front.
#[tauri::command]
pub fn dock_terminal(app: AppHandle, session: String) -> Result<(), String> {
    let (project, title) = {
        let dock = app.state::<Dock>();
        let roster = dock.roster.lock().unwrap();
        let agent = roster.get(&session).ok_or("That session is gone.")?;
        (agent.project.clone(), agent.title.clone())
    };
    let window = foreground::find_terminal(&crate::labels::folder_name(&project), &title).ok_or("Open its terminal tab")?;
    foreground::focus_window(window);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(shape: DockShape, right: bool, y: f64) -> DockPlace {
        DockPlace { monitor: String::new(), shape, right, y }
    }

    #[test]
    fn the_dock_sticks_to_its_edge_and_stays_on_the_monitor() {
        let area = (PhysicalPosition::new(3440, -200), PhysicalSize::new(2160, 3840));
        let size = PhysicalSize::new(60, 400);
        let side = |right, y| at(DockShape::Side, right, y);
        assert_eq!(beside(area, &side(false, 0.5), size, 0), PhysicalPosition::new(3440, 1520));
        assert_eq!(beside(area, &side(true, 0.5), size, 0), PhysicalPosition::new(5540, 1520));
        assert_eq!(beside(area, &side(false, 0.0), size, 0).y, -200);
        assert_eq!(beside(area, &side(false, 1.0), size, 0).y, 3240);
        assert_eq!(beside(area, &side(false, 0.5), PhysicalSize::new(60, 9000), 0).y, -200);
        // Opened, it grows around the same middle, also near a corner.
        let open = PhysicalSize::new(400, 1000);
        assert_eq!(beside(area, &side(false, 1.0), size, 1000).y + 200, beside(area, &side(false, 1.0), open, 1000).y + 500);

        let row = PhysicalSize::new(400, 60);
        assert_eq!(beside(area, &at(DockShape::Top, false, 0.5), row, 0), PhysicalPosition::new(4320, -200));
        assert_eq!(beside(area, &at(DockShape::Bottom, false, 1.0), row, 0), PhysicalPosition::new(5200, 3580));
        assert_eq!(beside(area, &at(DockShape::Corner, true, 1.0), row, 900), PhysicalPosition::new(5200, 3580));
    }

    #[test]
    fn the_first_bubble_stays_when_a_project_is_spread_out() {
        let top = |y, long: u32, shift| shifted(middle(1440, y, 560), shift, long, 1440) - long as i32 / 2;
        assert_eq!(top(0.5, 400, 0), 520);
        assert_eq!(top(0.5, 616, 108), 520);
        assert_eq!(top(1.0, 616, 108), 1440 - 616); // at the end of the screen it is as near as it gets
        assert_eq!(top(0.5, 2000, 800), -280); // the row knows what fits, so this is only not to crash
    }

    #[test]
    fn it_goes_to_the_edge_or_corner_nearest_to_the_mouse() {
        let to = |x, y, off| nearest((1000.0, 800.0), (x, y), off, 100.0);
        assert_eq!(to(5.0, 400.0, 0.0), (DockShape::Side, false, 0.5));
        assert_eq!(to(990.0, 400.0, 80.0), (DockShape::Side, true, 0.4)); // held below its middle
        assert_eq!(to(500.0, 20.0, 0.0), (DockShape::Top, false, 0.5));
        assert_eq!(to(750.0, 790.0, 0.0), (DockShape::Bottom, false, 0.75));
        assert_eq!(to(60.0, 90.0, 0.0), (DockShape::Corner, false, 0.0));
        assert_eq!(to(950.0, 760.0, 0.0), (DockShape::Corner, true, 1.0));
        assert_eq!(to(0.0, 120.0, 300.0), (DockShape::Side, false, 0.0));
    }
}
