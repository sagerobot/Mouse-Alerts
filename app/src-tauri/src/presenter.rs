use classify::{Classification, category};
use protocol::{AskedItem, Newcomer, AgentState, AgentStatus, Decision, JobAsk, ReplyAnswer, Request, RequestKind, Response, Told, Turn};
use serde_json::{json, Value};
use server::queue::{AlertQueue, Permit};
use server::reply::{Reply, ReplyDesk};
use server::transcript::NOTHING_TO_SAY;
use server::Presenter;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{oneshot, Notify};

/// The alert id the tray's "Test box" preview uses. Real alerts start at 1.
pub const TEST_BOX_ID: u64 = 0;

/// How long the box page may take to put an alert on screen before it counts as dead. A healthy
/// page takes well under 100 ms.
const SHOW_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a new box page may take to load. Generous: at login the whole PC is busy.
const WARM_TIMEOUT: Duration = Duration::from_secs(20);
/// Don't restart the daemon over a dead box this soon after launch, so a box that can never work
/// (e.g. a broken WebView2 install) can't cause a restart loop.
const MIN_UPTIME_FOR_RESTART: Duration = Duration::from_secs(120);
/// Give up on an ignored box just before the agents' own 600 s hook timeout.
const BACKSTOP: Duration = Duration::from_secs(590);
/// Longest a media call may hold up an alert. These ask another process (the player) to answer.
const MEDIA_TIMEOUT: Duration = Duration::from_secs(2);

/// The session an alert is about.
#[derive(Clone)]
struct Waiting {
    session: String,
    /// Its add-on passes on pictures.
    can_attach: bool,
    project_dir: String,
}

/// The alert that owns the box right now.
struct ActiveBox {
    id: u64,
    kind: RequestKind,
    session: String,
    /// The session to send a reply to, and whose next prompt makes this alert out of date.
    /// `None` for approvals.
    waiting: Option<Waiting>,
    /// The reply field is in use: it has the cursor, or text in it.
    drafting: bool,
    /// One of its pictures is open in the picture window.
    viewing: bool,
    /// The user put it somewhere, so it stays until they deal with it.
    moved: bool,
    decide: Option<oneshot::Sender<Verdict>>,
    shown: Option<oneshot::Sender<()>>,
}

/// What resolved the box.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Decision(Decision),
    /// The user's answers to its questions, or more than a yes or no.
    Answered(Response),
    /// The user's reply was handed to the session.
    Replied,
    /// The session was given a prompt, or its answer, somewhere else.
    Withdrawn,
}

/// The queue for the single alert box, and the state of whatever is in it.
pub struct Pending {
    pub queue: Arc<AlertQueue>,
    pub replies: Arc<ReplyDesk>,
    active: Mutex<Option<ActiveBox>>,
    /// Whether the box page has loaded and is listening for `ma://show`.
    page_ready: AtomicBool,
    page_ready_changed: Notify,
    started: Instant,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            queue: Arc::default(),
            replies: Arc::default(),
            active: Mutex::new(None),
            page_ready: AtomicBool::new(false),
            page_ready_changed: Notify::new(),
            started: Instant::now(),
        }
    }
}

impl Pending {
    fn open(&self, id: u64, kind: RequestKind, session: &str, waiting: Option<Waiting>) -> (oneshot::Receiver<Verdict>, oneshot::Receiver<()>) {
        let (decide, decided) = oneshot::channel();
        let (shown_tx, shown) = oneshot::channel();
        *self.active.lock().unwrap() =
            Some(ActiveBox { id, kind, session: session.to_string(), waiting, drafting: false, viewing: false, moved: false, decide: Some(decide), shown: Some(shown_tx) });
        (decided, shown)
    }

    fn close(&self, id: u64) {
        self.active.lock().unwrap().take_if(|a| a.id == id);
    }

    pub fn is_busy(&self) -> bool {
        self.active.lock().unwrap().is_some()
    }

    /// Whether the box shows an alert of `session`.
    pub fn is_about(&self, session: &str) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|a| a.session == session)
    }

    fn is_active(&self, id: u64) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|a| a.id == id)
    }

    fn waiting(&self, id: u64) -> Option<Waiting> {
        self.active.lock().unwrap().as_ref().filter(|a| a.id == id)?.waiting.clone()
    }

    fn is_drafting(&self, id: u64) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|a| a.id == id && a.drafting)
    }

    /// The folder alert `id` is about; empty when it isn't in the box.
    pub fn project_dir(&self, id: u64) -> String {
        self.waiting(id).map(|w| w.project_dir).unwrap_or_default()
    }

    /// The picture window now shows a picture from alert `id`, or has closed.
    pub fn set_viewing(&self, id: Option<u64>) {
        if let Some(a) = self.active.lock().unwrap().as_mut() {
            a.viewing = id == Some(a.id);
        }
    }

    fn is_viewing(&self, id: u64) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|a| a.id == id && a.viewing)
    }

    fn is_moved(&self, id: u64) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|a| a.id == id && a.moved)
    }

    fn mark_shown(&self, id: u64) {
        if let Some(a) = self.active.lock().unwrap().as_mut().filter(|a| a.id == id) {
            if let Some(tx) = a.shown.take() {
                let _ = tx.send(());
            }
        }
    }

    /// Deliver a click to the alert it was made on. False when that alert is no longer the one
    /// in the box: the click must not answer whatever replaced it.
    fn decide(&self, id: u64, verdict: Verdict) -> bool {
        let mut active = self.active.lock().unwrap();
        let Some(a) = active.as_mut().filter(|a| a.id == id) else { return false };
        match a.decide.take() {
            Some(tx) => tx.send(verdict).is_ok(),
            None => false,
        }
    }

    /// Resolve the current alert, if any, as Ask.
    pub fn defer_current(&self) {
        if let Some(tx) = self.active.lock().unwrap().as_mut().and_then(|a| a.decide.take()) {
            let _ = tx.send(Verdict::Decision(Decision::Ask));
        }
    }

    pub fn page_gone(&self) {
        self.page_ready.store(false, Ordering::SeqCst);
    }

    fn page_loaded(&self) {
        self.page_ready.store(true, Ordering::SeqCst);
        self.page_ready_changed.notify_waiters();
    }

    /// Wait until the box page is listening. False if it doesn't get there in time.
    pub async fn wait_for_page(&self) -> bool {
        let ready = async {
            loop {
                let changed = self.page_ready_changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if self.page_ready.load(Ordering::SeqCst) {
                    return;
                }
                changed.await;
            }
        };
        tokio::time::timeout(WARM_TIMEOUT, ready).await.is_ok()
    }
}

/// Undoes everything a box set up. A guard, so it also runs when the agent disconnects and the
/// whole `present` future is dropped with the box still on screen.
struct BoxCleanup {
    app: AppHandle,
    id: u64,
    keep_spotify: bool,
}

impl Drop for BoxCleanup {
    fn drop(&mut self) {
        self.app.state::<Pending>().close(self.id);
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(win) = app.get_webview_window("box") {
                crate::keys::leave(&app, &win);
                let _ = win.hide();
            }
            crate::viewer::box_closed(&app);
        });

        // The captured handle is only valid while this box is up.
        let st = self.app.state::<crate::settings_window::AppState>();
        *st.engage_hwnd.lock().unwrap() = None;

        // Resume whatever this box auto-paused, unless the user is heading to the terminal
        // (OK click, or focusing the matching VS Code window). `toggle_media` clears
        // `auto_paused` early, so the user's own control isn't fought here.
        let stay_paused = st.stay_paused_on_hide.load(Ordering::Relaxed);
        if st.auto_paused.swap(false, Ordering::Relaxed) && !stay_paused {
            let keep = self.keep_spotify;
            std::thread::spawn(move || foreground::resume_active_media(keep));
        }
    }
}

/// Run a media/window call that waits on another process, without letting a hung one hold up the
/// alert or freeze the UI thread.
pub async fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let task = tauri::async_runtime::spawn_blocking(f);
    match tokio::time::timeout(MEDIA_TIMEOUT, task).await {
        Ok(result) => result.ok(),
        Err(_) => {
            crate::boxlog::log("media: call timed out");
            None
        }
    }
}

fn emit_to_box(app: &AppHandle, event: &'static str, payload: Value) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("box") {
            let _ = win.emit(event, payload);
        } else {
            crate::boxlog::log(&format!("{event}: no box window to emit to"));
        }
    });
}

/// Get the alert on screen, repairing the box if it doesn't come up: a WebView2 page can die (or
/// its window go missing) while the daemon runs on for weeks. False when it can't be shown.
async fn deliver(app: &AppHandle, payload: &Value, mut shown: oneshot::Receiver<()>) -> bool {
    let pending = app.state::<Pending>();
    for attempt in 1..=2 {
        if pending.wait_for_page().await {
            emit_to_box(app, "ma://show", payload.clone());
            if matches!(tokio::time::timeout(SHOW_TIMEOUT, &mut shown).await, Ok(Ok(()))) {
                return true;
            }
        }
        crate::boxlog::log(&format!("present: box did not appear (attempt {attempt})"));
        if attempt == 1 {
            pending.page_gone();
            let app2 = app.clone();
            let rebuild = tauri::async_runtime::spawn_blocking(move || {
                crate::rebuild_window(&app2, "box")
            });
            if !matches!(tokio::time::timeout(WARM_TIMEOUT, rebuild).await, Ok(Ok(true))) {
                break;
            }
        }
    }
    if pending.started.elapsed() > MIN_UPTIME_FOR_RESTART {
        crate::boxlog::log("present: box is beyond repair -> restarting the daemon");
        let env = app.env();
        // Off the main thread on purpose: the main thread may be what is stuck. The pause lets
        // this alert's "ask in the terminal" answer reach its agent first.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            tauri::process::restart(&env);
        });
    }
    false
}

fn told(done: Result<String, String>) -> Told {
    match done {
        Ok(text) => Told { text, error: None },
        Err(e) => Told { error: Some(e), ..Default::default() },
    }
}

pub struct TauriPresenter {
    pub app: AppHandle,
}

impl Presenter for TauriPresenter {
    fn observe(&self, req: &Request) {
        if req.can_reply && req.kind == RequestKind::Notification && !req.has_background_tasks {
            crate::dock::finished(&self.app, req);
            if req.last_message.trim() == NOTHING_TO_SAY {
                if self.app.state::<crate::news::News>().count(&req.session_id) == 0 {
                    crate::dock::seen(&self.app, &req.session_id);
                }
            } else if crate::noting::is_quiet(&self.app, &req.session_id) {
                crate::dock::seen(&self.app, &req.session_id);
                crate::news::saw_last(&self.app, &req.session_id);
            }
        }
    }

    fn await_reply(&self, session: String) -> Pin<Box<dyn Future<Output = ReplyAnswer> + Send>> {
        let replies = self.app.state::<Pending>().replies.clone();
        Box::pin(async move { replies.wait(&session).await })
    }

    fn warmed(&self, session: &str, read: u64, written: u64, error: Option<String>) {
        crate::warm::warmed(&self.app, session, read, written, error);
    }

    fn listen(&self, session: String, warms: bool) -> Pin<Box<dyn Future<Output = ReplyAnswer> + Send>> {
        let replies = self.app.state::<Pending>().replies.clone();
        Box::pin(async move { replies.listen(&session, warms).await })
    }

    fn tell(&self, session: String, text: String) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move { Told { error: crate::chat::chat_write(app, session, text, Vec::new()).await.err(), ..Default::default() } })
    }

    fn hire(&self, session: String, folder: String, agents: Vec<Newcomer>) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            let asks = agents.into_iter().map(|a| crate::crew::Hire {
                folder: folder.clone(), name: a.name, icon: a.icon, job: a.job, know: a.know, program: a.program, leads: a.leads,
                by_session: session.clone(), ..Default::default()
            }).collect();
            told(crate::crew::hire(&app, asks).await.map(|all| crate::crew::who_came(&all)))
        })
    }

    fn start_chat(&self, session: String, folder: String, title: String, task: String, program: String) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move { told(crate::asked::start_chat(&app, &session, &folder, &title, &task, &program).await) })
    }

    fn pass_lead(&self, session: String, to: String) -> Told {
        told(crate::crew::pass_lead(&self.app, &session, &to))
    }

    fn asked(&self, session: String, items: Vec<AskedItem>) -> Told {
        told(crate::asked::change(&self.app, &session, &items))
    }

    fn say(&self, session: String, to: String, text: String, later: bool) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move { told(crate::team::send(&app, &session, &to, &text, later).await) })
    }

    fn change(&self, session: String, pid: u32, files: Vec<String>) -> Told {
        Told { error: crate::files::change(&self.app, &session, pid, files), ..Default::default() }
    }

    fn open_chat(&self, folder: String, program: String, role: String, session: String, task: String, is_new: bool) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            let root = folder.clone();
            let opened = if is_new {
                crate::roles::start_project(app.clone(), folder, program, role, &task).await
            } else if session.is_empty() {
                crate::roles::start_on(app.clone(), folder, program, role, &task).await
            } else {
                crate::omp::omp_start(app.clone(), folder, Some(session)).await
            };
            match opened {
                Ok(session) => {
                    let name = crate::labels::of(&crate::icons::root(root.as_ref()));
                    let _ = app.emit("ma://opened", json!({ "session": session, "project": name }));
                    Told { text: session, error: None }
                }
                Err(e) => Told { error: Some(e), ..Default::default() },
            }
        })
    }

    fn job(&self, ask: JobAsk) -> Pin<Box<dyn Future<Output = Turn> + Send>> {
        Box::pin(crate::jobs::ask(self.app.clone(), ask))
    }

    fn job_done(&self, id: u64) {
        crate::jobs::done(&self.app, id);
    }

    fn order(&self, pids: Vec<u32>, ids: Vec<u64>) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            told(crate::jobs::order(app, pids, ids).await)
        })
    }

    fn await_turn(&self, id: u64) -> Pin<Box<dyn Future<Output = Turn> + Send>> {
        Box::pin(crate::jobs::await_turn(self.app.clone(), id))
    }

    fn rules(&self) -> String {
        crate::jobs::rule(&self.app.state::<crate::settings_window::AppState>().config.lock().unwrap()).unwrap_or_default().into()
    }

    fn guessed(&self, session: &str, text: String) {
        let st = self.app.state::<crate::settings_window::AppState>();
        if !st.config.lock().unwrap().quick_reply.enabled {
            return;
        }
        let pending = self.app.state::<Pending>();
        let text = text.trim();
        if text.is_empty() || !pending.replies.guess(session, text.to_string()) {
            return;
        }
        let showing = pending.active.lock().unwrap().as_ref()
            .filter(|a| a.waiting.as_ref().is_some_and(|w| w.session == session))
            .map(|a| a.id);
        if let Some(id) = showing {
            emit_to_box(&self.app, "ma://guess", json!({ "id": id, "text": text }));
        }
    }

    fn runs(&self, req: &Request) -> Option<String> {
        crate::dock::who_runs(&self.app, &req.session_id, || req.started_by.clone())
    }

    fn status(&self, status: AgentStatus) {
        let session = status.session_id.clone();
        if crate::dock::who_runs(&self.app, &session, || foreground::started_by(status.pid)).is_some() {
            crate::dock::run_waits(&self.app, &session, status.state == AgentState::Waiting);
            return; // no bubble of its own
        }
        let works = status.state == AgentState::Working;
        if works && crate::dock::is_idle(&self.app, &session) {
            crate::files::begins(&self.app, &session);
        }
        let is_answered = crate::dock::status(&self.app, status);
        if works {
            crate::team::works(&self.app, &session);
        }
        if !is_answered {
            return;
        }
        // Answered in its terminal, so take the approval or question off the screen.
        let pending = self.app.state::<Pending>();
        pending.queue.answered(&session);
        let showing = pending.active.lock().unwrap().as_ref()
            .filter(|a| a.session == session && a.kind != RequestKind::Notification)
            .map(|a| a.id);
        if let Some(id) = showing {
            pending.decide(id, Verdict::Withdrawn);
        }
    }

    fn prompted(&self, session: &str) {
        crate::dock::prompted(&self.app, session);
        let pending = self.app.state::<Pending>();
        pending.queue.resumed(session);
        let showing = pending.active.lock().unwrap().as_ref()
            .filter(|a| a.waiting.as_ref().is_some_and(|w| w.session == session))
            .map(|a| (a.id, a.kind));
        if let Some((id, kind)) = showing {
            // A finished background task can wake the session while the user is mid-sentence. Let
            // them finish: Claude Code queues a reply that arrives while it is busy. A question
            // that has been answered can't take another answer.
            if kind == RequestKind::Question || !is_typing(&self.app, id) {
                pending.decide(id, Verdict::Withdrawn);
            }
        }
    }

    fn present(
        &self,
        req: Request,
        class: Classification,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            if req.kind == RequestKind::Notification && req.can_reply && crate::noting::is_quiet(&app, &req.session_id) {
                crate::noting::spoken_to(&app, &req.session_id);
                return Decision::Ask.into();
            }
            if req.kind == RequestKind::Notification && req.last_message.trim() == NOTHING_TO_SAY {
                return Decision::Ask.into();
            }
            alert(app, req, class).await
        })
    }

    fn present_quietly(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            if !crate::dock::is_listed(&app, &req.session_id) {
                return Decision::Ask.into(); // no bubble to show it on
            }
            let (alert, session) = (next_alert(), req.session_id.clone());
            let is_unseen = crate::dock::run_by(&app, &req.agent_id).is_some(); // it has no terminal the user could answer in
            let (asking, answered) = crate::dock::ask(&app, alert, &req, &class);
            // Claude Code only asks in the terminal once we let go, so do that when the user is there.
            tokio::select! {
                biased;
                Ok(response) = answered => return response,
                response = in_box(app.clone(), req, class, alert, true) => if response.decision != Decision::Ask { return response },
                () = crate::dock::at_terminal(&app, &session), if !is_unseen => {}
            }
            crate::dock::leave_to_terminal(asking, session);
            Decision::Ask.into()
        })
    }
}

/// Survives being bumped off the box by an approval, so a half-written reply does too.
fn next_alert() -> u64 {
    static ALERTS: AtomicU64 = AtomicU64::new(0);
    ALERTS.fetch_add(1, Ordering::Relaxed)
}

/// Get the user's answer to an alert, from the box or the chat.
async fn alert(app: AppHandle, req: Request, class: Classification) -> Response {
    let alert = next_alert();
    if req.kind == RequestKind::Notification {
        return in_box(app, req, class, alert, false).await;
    }
    let (_asking, answered) = crate::dock::ask(&app, alert, &req, &class);
    tokio::select! {
        biased;
        Ok(response) = answered => response,
        response = in_box(app, req, class, alert, false) => response,
    }
}

/// Take an alert through the queue and the box to its answer. `quiet`: no box, unless the user asks for it.
async fn in_box(app: AppHandle, req: Request, class: Classification, alert: u64, quiet: bool) -> Response {
    let mut asked_for = false; // the user picked it in the dock
    let mut is_parked = quiet && req.kind != RequestKind::Notification;
    let is_listed = || crate::dock::is_on(&app) && crate::dock::is_listed(&app, &req.session_id);
    // While the bubbles are out, one of them shows it instead. The box comes later, if it is still needed.
    let hold = || crate::dock::is_open(&app) && crate::dock::is_listed(&app, &req.session_id)
        && (req.kind != RequestKind::Notification || req.can_reply);
    let mut is_held = hold();
    let (queue, replies) = {
        let pending = app.state::<Pending>();
        (pending.queue.clone(), pending.replies.clone())
    };
    let source = alert_source(&req);
    let started = tokio::time::Instant::now();
    // While this exists, the session's mod holds on for a reply.
    let _open = req.can_reply.then(|| replies.alert(&req.session_id));
    let park = || async {
        let back = crate::dock::park(&app, alert);
        // For a helper it is only listed here, so it stays until its session goes on or its hook gives up.
        if req.patient || quiet { back.await } else { tokio::time::timeout_at(started + BACKSTOP, back).await.ok().flatten() }
    };
    loop {
        if let Some(why) = crate::quiet::why(&app).filter(|_| !quiet && !asked_for && !is_parked) {
            if req.kind == RequestKind::Notification {
                // Its bubble tells. Someone who comes back to the PC wants to see it, though, unless there is newer news by then.
                if why != crate::quiet::Why::Away {
                    return Decision::Ask.into();
                }
                let finished = crate::dock::finished_at(&app, &req.session_id);
                crate::quiet::over(&app).await;
                if finished != crate::dock::finished_at(&app, &req.session_id) {
                    return Decision::Ask.into();
                }
            } else if is_listed() {
                tokio::select! {
                    back = park() => match back {
                        Some(crate::dock::Unpark::Reopen) => asked_for = true,
                        _ => return Decision::Ask.into(),
                    },
                    () = crate::quiet::over(&app) => {}
                }
            } else if why == crate::quiet::Why::Away || req.patient {
                crate::quiet::over(&app).await; // nobody is at its terminal either
            } else {
                return Decision::Ask.into(); // in its terminal
            }
            is_held = hold();
            continue;
        }
        if std::mem::take(&mut is_held) && !is_parked {
            if req.kind == RequestKind::Notification {
                if !crate::dock::is_unseen_later(&app, &req.session_id).await {
                    return Decision::Ask.into();
                }
            } else {
                tokio::select! {
                    back = park() => match back {
                        Some(crate::dock::Unpark::Reopen) => asked_for = true,
                        _ => return Decision::Ask.into(),
                    },
                    () = crate::dock::closed(&app) => {}
                }
            }
        }
        if std::mem::take(&mut is_parked) {
            match park().await {
                Some(crate::dock::Unpark::Reopen) => asked_for = true,
                _ => return Decision::Ask.into(),
            }
        }
        let Some(permit) = queue.admit(req.kind, source).await else {
            // This session's notification is already up: let it show what the agent says now.
            if req.kind == RequestKind::Notification {
                replies.forget_guess(source);
                let (quick, is_default) = quick_replies(&app, &req);
                emit_to_box(&app, "ma://retarget", json!({
                    "source": source, "message": reply_message(&req),
                    "quickReplies": quick, "quickDefault": is_default,
                }));
            }
            return Decision::Ask.into();
        };
        if !asked_for && crate::quiet::why(&app).is_some() {
            continue; // it has got quiet while this waited in line
        }
        let outcome = show(&app, &req, &class, &permit, alert, asked_for).await;
        drop(permit);
        if matches!(outcome, Outcome::Deferred) {
            crate::dock::ignored(&app, &req.session_id);
        }
        match outcome {
            Outcome::Decided(_) if req.kind == RequestKind::Notification => {
                queue.acknowledge(source);
                crate::dock::seen(&app, source);
                crate::news::saw_last(&app, source);
                return Decision::Ask.into();
            }
            Outcome::Decided(Decision::Ask) | Outcome::Deferred if req.kind != RequestKind::Notification => {
                // Not answered here, so far. It may be in the terminal; until then the dock
                // can bring it back.
                is_parked = true;
            }
            Outcome::Decided(d) => return d.into(),
            Outcome::Answered(response) => return response,
            Outcome::Deferred | Outcome::Withdrawn | Outcome::Replied => return Decision::Ask.into(),
            Outcome::Preempted => {} // back in line, behind the approval
        }
    }
}

/// Which queue slot a notification uses: its session, so two agents in one project each get their
/// own box and a reply can't go to the wrong one. The project when the session is unknown.
fn alert_source(req: &Request) -> &str {
    if req.session_id.is_empty() { &req.project } else { &req.session_id }
}

/// The user's quick replies for what the agent said, and whether they are the general ones rather than
/// for a phrase in it. `None` when there is nothing to reply to, or they turned quick replies off.
fn quick_replies(app: &AppHandle, req: &Request) -> (Option<Vec<String>>, bool) {
    if !req.can_reply || req.kind != RequestKind::Notification {
        return (None, false);
    }
    quick_replies_to(app, &req.last_message)
}

/// The same for a `message` that can be replied to.
pub fn quick_replies_to(app: &AppHandle, message: &str) -> (Option<Vec<String>>, bool) {
    let st = app.state::<crate::settings_window::AppState>();
    let cfg = st.config.lock().unwrap();
    if !cfg.quick_reply.enabled {
        return (None, false);
    }
    let replies = classify::resolve_quick_replies(message, &cfg.quick_reply);
    let is_default = replies == cfg.quick_reply.default;
    (Some(replies), is_default)
}

/// What to show above the reply field: the end of what the agent said, which is where it asks.
fn reply_message(req: &Request) -> Option<&str> {
    const MAX_CHARS: usize = 20_000;
    let text = req.last_message.trim();
    if !req.can_reply || text.is_empty() {
        return None;
    }
    let start = text.char_indices().rev().nth(MAX_CHARS - 1).map_or(0, |(i, _)| i);
    // Start at a paragraph, so the formatting isn't cut in half.
    let text = &text[start..];
    let paragraph = if start == 0 { 0 } else { text.find("\n\n").map_or(0, |i| i + 2) };
    Some(&text[paragraph..])
}

/// The user right-clicked a field.
#[tauri::command]
pub fn paste(window: tauri::WebviewWindow) {
    if window.is_focused().unwrap_or(false) { // or it would go to another program
        foreground::paste();
    }
}

/// Open a link from the agent's message in the browser.
#[tauri::command]
pub fn open_link(url: String) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open::that_detached(url);
    }
}

/// The user is writing a reply in alert `id` right now, or has its picture open, so nothing may take
/// the box away.
fn is_typing(app: &AppHandle, id: u64) -> bool {
    let pending = app.state::<Pending>();
    pending.is_viewing(id)
        || pending.is_drafting(id)
            && app.get_webview_window("box").is_some_and(|w| w.is_focused().unwrap_or(false))
}

async fn until_not_typing(app: &AppHandle, id: u64) {
    while is_typing(app, id) {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// Whether `hwnd` is one of our own windows, which is not a place to send the user back to.
fn is_ours(app: &AppHandle, hwnd: isize) -> bool {
    app.webview_windows().values().any(|w| w.hwnd().is_ok_and(|h| h.0 as isize == hwnd))
}

/// How one showing of a box ended.
enum Outcome {
    /// The user replied to the agent from the box.
    Replied,
    /// The user answered its questions, or said more than yes or no.
    Answered(Response),
    /// The user clicked something.
    Decided(Decision),
    /// It was answered somewhere else.
    Withdrawn,
    /// Nobody answered here (moved on, timed out, or the box can't be shown): ask in the terminal.
    Deferred,
    /// An approval or question needs the box more than this notification does.
    Preempted,
}

/// Show one alert in the box and wait for it to be resolved.
async fn show(app: &AppHandle, req: &Request, class: &Classification, permit: &Permit, alert: u64, asked_for: bool) -> Outcome {
    let id = permit.id();
    let project = req.project.clone();
    // Read after queueing, so a setting changed meanwhile applies.
    let cfg = app.state::<crate::settings_window::AppState>().config.lock().unwrap().clone();
    let keep_spotify = cfg.keep_spotify_playing;

    // Capture the window the user is on (e.g. a fullscreen video) before our box can steal focus,
    // for a later Esc on engage, and to go back there once they have typed something.
    {
        let st = app.state::<crate::settings_window::AppState>();
        *st.engage_hwnd.lock().unwrap() = foreground::foreground_window_handle().filter(|h| !is_ours(app, *h));
        // "Heading to the terminal": set below only if this box ends in OK or VS Code focus.
        st.stay_paused_on_hide.store(false, Ordering::Relaxed);
    }

    let (decided, shown) = app.state::<Pending>().open(
        id, req.kind, &req.session_id, (req.kind != RequestKind::Approval).then(|| Waiting {
            session: req.session_id.clone(),
            can_attach: req.can_attach,
            project_dir: req.project_dir.clone(),
        }));
    let _cleanup = BoxCleanup { app: app.clone(), id, keep_spotify };

    // Auto-pause media when a question appears (notifications pause on the OK click instead).
    // `BoxCleanup` resumes it once the question is resolved, answered or not.
    if server::should_auto_pause(req.kind, cfg.pause_on_alert, cfg.game_mode)
        && bounded(move || foreground::pause_active_media(keep_spotify)).await == Some(true)
    {
        app.state::<crate::settings_window::AppState>().auto_paused.store(true, Ordering::Relaxed);
    }

    let at_terminal = foreground::is_watching(
        foreground::current_foreground().as_ref(), &project, &req.window_title);
    let play_sound = !asked_for && crate::settings_window::should_play_sound(
        cfg.sound_enabled, cfg.sound_only_when_away, at_terminal);

    let kind = match req.kind {
        RequestKind::Question => "question",
        RequestKind::Approval => "approval",
        RequestKind::Notification => "notification",
    };
    let cat = category(&req.tool, &req.detail).as_str();
    let peacock = crate::peacock::resolve(&req.project_dir);

    let (quick, quick_default) = quick_replies(app, req);

    let payload = json!({
        "id":           id,
        "kind":         kind,
        "project":      if req.project_dir.is_empty() { req.project.clone() } else { crate::labels::of(req.project_dir.as_ref()) },
        "tool":         req.tool,
        "summary":      req.summary,
        "detail":       req.detail,
        "diff":         req.diff,
        "plan":         req.plan,
        "yes":          req.yes,
        "canRefuse":    req.can_refuse,
        "forSession":   req.for_session,
        "takesReason":  req.takes_reason,
        "questions":    req.questions,
        "dangerous":    class.dangerous,
        "reasons":      class.reasons,
        "category":     cat,
        "peacockColor": peacock,
        "theme":        cfg.theme,
        "textScale":    cfg.text_scale,
        "voice":        crate::voice::is_on(&cfg),
        "reduceMotion": cfg.reduce_motion,
        "playSound":    play_sound,
        "themeFaithful": cfg.theme_faithful,
        "soundChime":    cfg.sound_chime,
        "soundVolume":   cfg.sound_volume,
        "answerable":    (cfg.answer_from_box || req.patient) && !req.questions.is_empty(),
        "background":    req.patient,
        "source":         alert_source(req),
        "alert":          alert,
        "canReply":       req.can_reply,
        "message":        reply_message(req),
        "quickReplies":   quick,
        "quickDefault":   quick_default,
        "guess":          quick.is_some().then(|| app.state::<Pending>().replies.guessed(&req.session_id)).flatten(),
    });

    // The page resizes the hidden window to fit, then invokes box_ready, which positions and
    // shows it. These lines and the "show:" line bracket that round trip in box.log.
    crate::boxlog::log(&format!("present: emit ma://show id={id} kind={kind} project={project}"));
    if !deliver(app, &payload, shown).await {
        return Outcome::Deferred;
    }

    tokio::select! {
        biased;
        verdict = decided => match verdict {
            Ok(Verdict::Decision(d)) => Outcome::Decided(d),
            Ok(Verdict::Replied) => Outcome::Replied,
            Ok(Verdict::Answered(response)) => Outcome::Answered(response),
            Ok(Verdict::Withdrawn) | Err(_) => Outcome::Withdrawn,
        },
        _ = async { permit.preempted().await; until_not_typing(app, id).await } => Outcome::Preempted,
        reason = watch_for_dismiss(app, id, req, cfg.suppress_in_vscode, cfg.close_when_left) => {
            if matches!(reason, DismissReason::VsCodeFocus) {
                // Going to the terminal to deal with it there: keep media paused.
                app.state::<crate::settings_window::AppState>()
                    .stay_paused_on_hide.store(true, Ordering::Relaxed);
            }
            Outcome::Deferred
        }
        _ = async { tokio::time::sleep(BACKSTOP).await; until_not_typing(app, id).await } => Outcome::Deferred,
    }
}

/// Why `watch_for_dismiss` resolved — used by `present()` to decide whether the auto-paused
/// media should stay paused (the user is heading to the terminal) or resume (they moved on/
/// stepped away).
enum DismissReason {
    /// The user switched focus into the matching project's VS Code window — heading to the
    /// terminal to answer there, so paused media should STAY paused.
    VsCodeFocus,
    /// The cursor stayed away from the box for `DISMISS_AFTER` — the user stepped away/moved
    /// on, so paused media should RESUME.
    MouseAway,
}

/// Resolves once the shown box should close by itself, which then counts as Ask: the user went to the agent's own window
/// (`suppress_in_vscode`), or left the box alone for a moment (`close_when_left`). Neither applies while they write in it.
/// With both off it stays until a click, or the absolute backstop timer in `present`.
async fn watch_for_dismiss(app: &AppHandle, id: u64, req: &Request, at_its_window: bool, when_left: bool) -> DismissReason {
    use std::time::{Duration, Instant};
    const POLL: Duration = Duration::from_millis(150);
    const DISMISS_AFTER: Duration = Duration::from_secs(5);
    const BUFFER_PX: i32 = 40;

    if !at_its_window && !when_left {
        // Never proactively dismiss: keep the box up until clicked / absolute backstop fires.
        std::future::pending::<DismissReason>().await;
    }

    let mut away_since: Option<Instant> = None;
    loop {
        tokio::time::sleep(POLL).await;
        if app.state::<Pending>().is_drafting(id) {
            away_since = None;
            continue;
        }

        if at_its_window && foreground::is_watching(foreground::current_foreground().as_ref(), &req.project, &req.window_title) {
            return DismissReason::VsCodeFocus;
        }

        if !when_left {
            continue;
        }
        // Mouse-away timer — only once the box is actually shown at the cursor.
        let Some(win) = app.get_webview_window("box") else { continue };
        if !win.is_visible().unwrap_or(false) {
            away_since = None; // box not up yet; don't count time as "away"
            continue;
        }
        let pending = app.state::<Pending>();
        if pending.is_viewing(id) || pending.is_moved(id) {
            away_since = None;
            continue;
        }
        let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { continue };
        let rect = foreground::Rect {
            left: pos.x,
            top: pos.y,
            right: pos.x + size.width as i32,
            bottom: pos.y + size.height as i32,
        };
        let outside = foreground::cursor_position()
            .map(|(cx, cy)| foreground::cursor_outside(cx, cy, rect, BUFFER_PX))
            .unwrap_or(false);
        if outside {
            if away_since.get_or_insert_with(Instant::now).elapsed() >= DISMISS_AFTER {
                return DismissReason::MouseAway;
            }
        } else {
            away_since = None; // re-entered the box/buffer → reset the timer
        }
    }
}

/// Called by the frontend once it has loaded and registered the `ma://show` listener.
/// Hides the off-screen warm-up window (see the launch warm-up in `lib.rs`) — unless a
/// real box is already pending, in which case we must not clobber a request that arrived
/// during startup.
#[tauri::command]
pub fn warm_done(app: AppHandle) {
    let pending = app.state::<Pending>();
    pending.page_loaded();
    if pending.is_busy() {
        return;
    }
    if let Some(win) = app.get_webview_window("box") {
        let _ = win.hide();
    }
}

/// Called by the frontend after it has resized the box window to fit its content.
/// Positions the box so the primary button (`anchor_x`/`anchor_y`, CSS px from the window's
/// top-left — the Approve button's center) lands under the cursor, monitor-clamped, then shows
/// it. Anchoring the button at the cursor means one-click approval and keeps the box growing
/// *upward*, so its bottom (the buttons) can never fall off the screen.
#[tauri::command]
pub fn box_ready(app: AppHandle, id: u64, anchor_x: f64, anchor_y: f64) {
    let pending = app.state::<Pending>();
    if id != TEST_BOX_ID && !pending.is_active(id) {
        crate::boxlog::log(&format!("box_ready: id={id} was withdrawn -> not showing"));
        return;
    }
    if let Some(win) = app.get_webview_window("box") {
        // A Show Desktop (Win+D) while a box was up leaves this window minimized, and a
        // plain show() on a minimized window keeps it invisible forever — restore it first.
        if win.is_minimized().unwrap_or(false) {
            crate::boxlog::log("box_ready: window was minimized -> unminimizing");
            let _ = win.unminimize();
        }
        if crate::settings_window::take_centered_box() {
            crate::center_box_on_screen(&app, &win); // "Test box" preview → screen center
        } else {
            crate::position_box_at_cursor(&app, &win, Some((anchor_x, anchor_y)));
        }
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        crate::verify_box_on_screen(&app, &win);
        crate::keys::offer(&app);
        pending.mark_shown(id);
    } else {
        crate::boxlog::log("box_ready: no box window exists");
    }
}

/// The box's content outgrew the window: make it `height` CSS px tall. The bottom edge stays put,
/// and with it the button under the cursor, unless that would push the top off the monitor.
#[tauri::command]
pub fn box_grow(app: AppHandle, height: f64) {
    let Some(win) = app.get_webview_window("box") else { return };
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { return };
    let height = (height * win.scale_factor().unwrap_or(1.0)).ceil() as u32;
    let top = win.current_monitor().ok().flatten().map_or(i32::MIN, |m| m.position().y);
    let y = (pos.y + size.height as i32 - height as i32).max(top);
    let _ = win.set_size(tauri::PhysicalSize::new(size.width, height));
    let _ = win.set_position(tauri::PhysicalPosition::new(pos.x, y));
}

/// Called by the frontend when the user clicks OK on a qualifying (waiting/question) alert —
/// the affirmative "I'm dealing with it now" action. Pauses media and/or exits fullscreen per
/// the live settings. A no-op when `game_mode` is on. Ignoring the box (× / auto-dismiss) does
/// not call this, so it never fires for ignored alerts.
///
/// Sets `stay_paused_on_hide`: OK means the user is heading to the terminal, so the box-hide
/// handler in `present()` must NOT resume whatever this box auto-paused (Question only —
/// `auto_paused` is never set for a Notification, so this is harmless there).
#[tauri::command]
pub async fn engage_alert(app: AppHandle) {
    let (pause, exit_fs, game, keep_spotify) = {
        let st = app.state::<crate::settings_window::AppState>();
        let cfg = st.config.lock().unwrap();
        (cfg.pause_on_alert, cfg.exit_fullscreen_on_alert, cfg.game_mode, cfg.keep_spotify_playing)
    };
    app.state::<crate::settings_window::AppState>()
        .stay_paused_on_hide
        .store(true, std::sync::atomic::Ordering::Relaxed);
    if game {
        return;
    }
    let target = if exit_fs {
        *app.state::<crate::settings_window::AppState>().engage_hwnd.lock().unwrap()
    } else {
        None
    };
    // Exit fullscreen FIRST — it steals foreground to the watched window so its Esc lands.
    // The pause MUST come after: a media key injected *before* this foreground change races
    // it and gets dropped/misrouted (the box was still foreground when it was queued). Sending
    // the pause last, against the now-stable foreground, makes it reliable — and by then the
    // video is already windowed, so the media key pauses it cleanly either way.
    bounded(move || {
        if let Some(h) = target.filter(|h| foreground::is_fullscreen(*h)) {
            foreground::exit_fullscreen(h);
        }
        if pause {
            foreground::pause_active_media(keep_spotify);
        }
    })
    .await;
}

/// Manual media toggle from the box's pause/play button. Clears `auto_paused` — using it means
/// the user took control, so resume-on-ignore won't fight them.
#[tauri::command]
pub async fn toggle_media(app: AppHandle) {
    let keep = { app.state::<crate::settings_window::AppState>().config.lock().unwrap().keep_spotify_playing };
    app.state::<crate::settings_window::AppState>().auto_paused.store(false, std::sync::atomic::Ordering::Relaxed);
    bounded(move || foreground::toggle_active_media(keep)).await;
}

/// Whether the reply field of alert `id` is in use (has the cursor, or text in it).
#[tauri::command]
pub fn set_drafting(app: AppHandle, id: u64, drafting: bool) {
    if let Some(a) = app.state::<Pending>().active.lock().unwrap().as_mut().filter(|a| a.id == id) {
        a.drafting = drafting;
    }
}

/// The user is dragging the box by its top bar: move the window with the mouse until they let go.
/// (`x`, `y`) is the spot they grabbed, in CSS px.
#[tauri::command]
pub fn drag_box(app: AppHandle, id: u64, x: f64, y: f64) {
    if let Some(a) = app.state::<Pending>().active.lock().unwrap().as_mut().filter(|a| a.id == id) {
        a.moved = true;
    }
    if let Some(win) = app.get_webview_window("box") {
        // The mouse has moved on since: put that spot back under it.
        if let (Ok(cursor), Ok(scale)) = (app.cursor_position(), win.scale_factor()) {
            let _ = win.set_position(tauri::PhysicalPosition::new((cursor.x - x * scale) as i32, (cursor.y - y * scale) as i32));
        }
        let _ = win.start_dragging();
    }
}

/// Point the agent at `pictures`; it can open files itself.
fn name_pictures(mut text: String, pictures: &[String]) -> String {
    for path in pictures {
        if !text.is_empty() {
            text += "\n\n";
        }
        text += "I attached a picture. Open this file to see it: ";
        text += path;
    }
    text
}

/// The bytes of a picture that alert `id`'s message shows.
#[tauri::command(async)]
pub fn load_picture(app: AppHandle, id: u64, path: String) -> Result<tauri::ipc::Response, String> {
    let project = app.state::<Pending>().project_dir(id);
    crate::pictures::load(project.as_ref(), &path).map(tauri::ipc::Response::new).ok_or_else(|| "not a picture".into())
}

/// Send what the user typed in alert `id` to the session it is about, then close the box and put
/// them back where they were. An error means it was NOT sent; the box stays up with their text.
#[tauri::command]
pub async fn submit_reply(app: AppHandle, id: u64, text: String, pictures: Vec<String>) -> Result<(), String> {
    if id == TEST_BOX_ID {
        submit_decision(app, id, "ask".into(), None); // the preview has nobody to answer: just close
        return Ok(());
    }
    let (waiting, replies) = {
        let pending = app.state::<Pending>();
        (pending.waiting(id), pending.replies.clone())
    };
    let waiting = waiting.ok_or("That alert has already closed.")?;
    crate::team::is_spoken_to(&app, &waiting.session);
    let (written, from) = (text.clone(), crate::news::extent(&app, &waiting.session).await);
    // A session started before its add-on took pictures would drop them without a word.
    let reply = if waiting.can_attach {
        Reply { text, pictures, ..Default::default() }
    } else {
        Reply { text: name_pictures(text, &pictures), ..Default::default() }
    };
    replies.send(&waiting.session, reply).await?;
    crate::news::wrote(&app, &waiting.session, written, from);
    return_focus(&app);
    app.state::<Pending>().decide(id, Verdict::Replied);
    Ok(())
}

/// Give the agent the user's answers to alert `id`'s questions, then put them back where they were.
#[tauri::command]
pub fn submit_answers(app: AppHandle, id: u64, answers: Vec<String>) -> Result<(), String> {
    if id == TEST_BOX_ID {
        submit_decision(app, id, "ask".into(), None);
        return Ok(());
    }
    let pending = app.state::<Pending>();
    if pending.is_active(id) {
        return_focus(&app); // while the box is still up: only the window in front may pass it on
    }
    if pending.decide(id, Verdict::Answered(Response { decision: Decision::Allow, answers })) { Ok(()) } else { Err("That question has already closed.".into()) }
}

/// Go back to the window the user was on when the box appeared.
fn return_focus(app: &AppHandle) {
    let hwnd = *app.state::<crate::settings_window::AppState>().engage_hwnd.lock().unwrap();
    if let Some(hwnd) = hwnd {
        foreground::focus_window(hwnd);
    }
}

/// Tauri command called by the frontend when the user clicks Approve / Deny / Dismiss.
/// `decision` is one of "allow", "deny", or "ask"; `id` is the alert the button belonged to. `answers`: as in `Response`.
#[tauri::command]
pub fn submit_decision(app: AppHandle, id: u64, decision: String, answers: Option<Vec<String>>) {
    let d = match decision.as_str() {
        "allow" => Decision::Allow,
        "deny" => Decision::Deny,
        _ => Decision::Ask,
    };
    let pending = app.state::<Pending>();
    let verdict = match answers.filter(|a| !a.is_empty()) {
        Some(answers) => Verdict::Answered(Response { decision: d, answers }),
        None => Verdict::Decision(d),
    };
    if d == Decision::Deny && matches!(verdict, Verdict::Answered(_)) && pending.is_active(id) {
        return_focus(&app); // they typed in it
    }
    if pending.decide(id, verdict) {
        return;
    }
    if pending.is_busy() {
        crate::boxlog::log(&format!("submit: ignored a click on alert {id}, no longer in the box"));
    } else if let Some(win) = app.get_webview_window("box") {
        // Nothing is waiting (e.g. the "Test box" preview), so any click just closes the box.
        crate::keys::leave(&app, &win);
        let _ = win.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_only_answers_the_alert_it_was_made_on() {
        let p = Pending::default();
        let (mut first, _) = p.open(1, RequestKind::Approval, "", None);
        assert!(p.decide(1, Verdict::Decision(Decision::Allow)));
        assert_eq!(first.try_recv(), Ok(Verdict::Decision(Decision::Allow)));

        // The second click of a double-click lands after the next alert took the box.
        let (mut second, _) = p.open(2, RequestKind::Approval, "", None);
        assert!(!p.decide(1, Verdict::Decision(Decision::Allow)));
        assert!(!p.decide(TEST_BOX_ID, Verdict::Decision(Decision::Allow)));
        assert!(second.try_recv().is_err());
        assert!(p.decide(2, Verdict::Decision(Decision::Deny)));
        assert_eq!(second.try_recv(), Ok(Verdict::Decision(Decision::Deny)));
    }

    #[test]
    fn closing_an_old_alert_leaves_the_current_one() {
        let p = Pending::default();
        let _first = p.open(1, RequestKind::Approval, "", None);
        let _second = p.open(2, RequestKind::Approval, "", None);
        p.close(1);
        assert!(p.is_active(2));
        p.close(2);
        assert!(!p.is_busy());
    }

    #[test]
    fn the_reply_box_shows_the_end_of_a_long_message() {
        let mut req = Request { can_reply: true, last_message: "é".repeat(20_000) + " Merge it?\n", ..Default::default() };
        let shown = reply_message(&req).unwrap();
        assert_eq!(shown.chars().count(), 20_000);
        assert!(shown.ends_with("Merge it?"));
        req.last_message = "x".repeat(20_000) + "\n\n- **Whole** list";
        assert_eq!(reply_message(&req).unwrap(), "- **Whole** list");
        assert_eq!(name_pictures("hi".into(), &[]), "hi");
        assert_eq!(name_pictures(String::new(), &[r"C:\1.png".into()]), r"I attached a picture. Open this file to see it: C:\1.png");
        req.can_reply = false;
        assert!(reply_message(&req).is_none());
    }

    #[test]
    fn two_sessions_in_one_project_do_not_share_a_box() {
        let a = Request { project: "p".into(), session_id: "a".into(), ..Default::default() };
        let b = Request { project: "p".into(), session_id: "b".into(), ..Default::default() };
        assert_ne!(alert_source(&a), alert_source(&b));
        assert_eq!(alert_source(&Request { project: "p".into(), ..Default::default() }), "p");
    }
}
