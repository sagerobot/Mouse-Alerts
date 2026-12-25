use classify::{classify, Classification, Config};
use foreground::{is_watching, ForegroundInfo};
use protocol::{write_frame, AgentStatus, AskedItem, Decision, Incoming, ModMessage, Newcomer, ReplyAnswer, JobAsk, Request, RequestKind, Response, Told, Turn};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub mod queue;
pub mod reply;
pub mod roster;
/// Here so that the app needs no dependency of its own on it.
pub use transcript;

pub trait Presenter: Send + Sync + 'static {
    /// Called for every request before any suppression decision, so side-effects like caching
    /// the last message happen even when the box is suppressed. Default: no-op.
    fn observe(&self, _req: &Request) {}
    fn present(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>>;
    /// The same without an alert: it only shows on the bubble of its session, for the user to come to.
    fn present_quietly(&self, _req: Request, _class: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        Box::pin(async { Decision::Ask.into() })
    }
    /// Our add-on in the agent is holding on for the reply to `session`'s alert.
    fn await_reply(&self, _session: String) -> Pin<Box<dyn Future<Output = ReplyAnswer> + Send>> {
        Box::pin(async { ReplyAnswer::default() })
    }
    /// A session kept its cache warm, or couldn't.
    fn warmed(&self, _session: &str, _read: u64, _written: u64, _error: Option<String>) {}
    /// Our add-on in `session` is holding on for whatever the user writes to it.
    fn listen(&self, _session: String, _warms: bool) -> Pin<Box<dyn Future<Output = ReplyAnswer> + Send>> {
        Box::pin(async { ReplyAnswer::default() })
    }
    /// `session` was given a prompt or an answer, so it is no longer waiting for the user.
    fn prompted(&self, _session: &str) {}
    /// The agent expects the user to answer `session`'s alert with `text`.
    fn guessed(&self, _session: &str, _text: String) {}
    /// `session` hires lasting agents for the user.
    fn hire(&self, _session: String, _folder: String, _agents: Vec<Newcomer>) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told::default() })
    }
    /// `session` starts a chat for one job.
    fn start_chat(&self, _session: String, _folder: String, _title: String, _task: String, _program: String) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told::default() })
    }
    /// The agent called `to` leads the project of `session` from now on.
    fn pass_lead(&self, _session: String, _to: String) -> Told {
        Told::default()
    }
    /// Read or change the list of what the user asked for in the project of `session`.
    fn asked(&self, _session: String, _items: Vec<AskedItem>) -> Told {
        Told::default()
    }
    /// Send `text` to `session`, as if the user wrote it.
    fn tell(&self, _session: String, _text: String) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told { error: Some("Mouse Alerts can't do that.".into()), ..Default::default() } })
    }
    fn open_chat(&self, _folder: String, _program: String, _role: String, _session: String, _task: String, _is_new: bool) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told { error: Some("Mouse Alerts can't do that.".into()), ..Default::default() } })
    }
    /// The session of the agent that runs the one `req` is from, for itself: the user doesn't see that one.
    fn runs(&self, _req: &Request) -> Option<String> {
        None
    }
    /// A session says what it is doing.
    fn status(&self, _status: AgentStatus) {}
    /// An agent writes to others of its project.
    fn say(&self, _session: String, _to: String, _text: String, _later: bool) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told { error: Some("Mouse Alerts can't do that.".into()), ..Default::default() } })
    }
    /// An agent is about to change files: an error if it shouldn't yet.
    fn change(&self, _session: String, _pid: u32, _files: Vec<String>) -> Told {
        Told::default()
    }
    /// An agent is about to run a command: whether it may. Dropped when the agent hangs up.
    fn job(&self, _ask: JobAsk) -> Pin<Box<dyn Future<Output = Turn> + Send>> {
        Box::pin(async { Turn { go: true, ..Default::default() } })
    }
    fn job_done(&self, _id: u64) {}
    /// The lead of a project puts its waiting jobs in order.
    fn order(&self, _pids: Vec<u32>, _ids: Vec<u64>) -> Pin<Box<dyn Future<Output = Told> + Send>> {
        Box::pin(async { Told::default() })
    }
    fn await_turn(&self, _id: u64) -> Pin<Box<dyn Future<Output = Turn> + Send>> {
        Box::pin(async { Turn { go: true, ..Default::default() } })
    }
    /// What agents should know about sharing the PC.
    fn rules(&self) -> String {
        String::new()
    }
}

/// Whether a sub-agent's request gets no alert, but only shows on the bubble of its agent.
pub fn suppress_subagent(req: &Request, cfg: &Config) -> bool {
    !req.agent_id.is_empty() && !cfg.subagent_alerts && !req.patient
}

/// Whether a request should be silently dropped because Claude only stopped to wait on a
/// background task it started. True ONLY for a Notification with the flag on and background
/// tasks pending — never for Approval/Question (those never carry the flag).
pub fn suppress_notification(kind: RequestKind, has_bg: bool, flag: bool) -> bool {
    flag && has_bg && matches!(kind, RequestKind::Notification)
}

/// Whether to auto-pause media when an alert box appears: only for Question, only when
/// `pause_on_alert` is on and `game_mode` (master switch) is off. Notifications do NOT
/// auto-pause on appearance — they already pause on the user's OK click (`engage_alert`).
/// Pure → unit-tested; the SMTC pause itself is untestable glue in the presenter.
pub fn should_auto_pause(kind: RequestKind, pause_on_alert: bool, game_mode: bool) -> bool {
    pause_on_alert && !game_mode && matches!(kind, RequestKind::Question)
}

pub async fn handle_request(
    mut req: Request,
    cfg: &Config,
    fg: Option<ForegroundInfo>,
    presenter: &dyn Presenter,
) -> Response {
    if let Some(agent) = presenter.runs(&req) {
        if req.kind == RequestKind::Notification {
            return Decision::Ask.into(); // it reports to the agent that runs it
        }
        // What it needs shows on that one's bubble, like that of any helper.
        req.agent_id = std::mem::replace(&mut req.session_id, agent);
        if !req.program.is_empty() {
            req.helper = req.program.clone();
        }
    }
    if suppress_subagent(&req, cfg) {
        let class = classify(&req.tool, &req.detail, &req.project_dir, cfg);
        return presenter.present_quietly(req, class).await;
    }
    presenter.observe(&req);
    if suppress_notification(req.kind, req.has_background_tasks, cfg.suppress_on_background_tasks) {
        return Decision::Ask.into(); // Claude only paused for a background task → stay silent
    }
    if cfg.suppress_in_vscode && !req.patient && is_watching(fg.as_ref(), &req.project, &req.window_title) {
        return Decision::Ask.into(); // suppressed: defer to Claude's normal prompt
    }
    let class = classify(&req.tool, &req.detail, &req.project_dir, cfg);
    presenter.present(req, class).await
}

/// Accept-loop over the named pipe. One request/response per connection. `config` is read for
/// every request, so settings changed in the panel apply without a restart.
pub async fn run<P, C>(config: C, presenter: Arc<P>) -> !
where
    P: Presenter,
    C: Fn() -> Config + Send + Sync + 'static,
{
    /// ERROR_NO_DATA: a fire-and-forget client wrote its frame and left before we got to
    /// `connect`. The frame is still in the pipe.
    const CLIENT_ALREADY_LEFT: i32 = 232;
    use tokio::io::AsyncReadExt;
    use tokio::net::windows::named_pipe::ServerOptions;

    let mut first = true;
    loop {
        let server = match ServerOptions::new()
            .first_pipe_instance(first)
            .create(protocol::PIPE_NAME)
        {
            Ok(s) => s,
            Err(e) => {
                eprintln!("server: pipe create failed: {e}");
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            }
        };
        first = false;

        if let Err(e) = server.connect().await {
            if e.raw_os_error() != Some(CLIENT_ALREADY_LEFT) {
                continue;
            }
        }

        let cfg = config();
        let presenter = presenter.clone();
        tokio::spawn(async move {
            let mut server = server;
            // Read one length-prefixed frame.
            let mut len_buf = [0u8; 4];
            if server.read_exact(&mut len_buf).await.is_err() { return; }
            let len = u32::from_le_bytes(len_buf) as usize;
            const MAX_FRAME: usize = 4 * 1024 * 1024;
            if len > MAX_FRAME {
                return;
            }
            let mut buf = vec![0u8; len];
            if server.read_exact(&mut buf).await.is_err() { return; }
            let req = match serde_json::from_slice(&buf) {
                Ok(Incoming::Alert(req)) => req,
                Ok(Incoming::Mod(ModMessage::Prompted { session_id })) => {
                    presenter.prompted(&session_id);
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Guessed { session_id, text })) => {
                    presenter.guessed(&session_id, text);
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Warmed { session_id, read, written, error })) => {
                    presenter.warmed(&session_id, read, written, error);
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Hire { session_id, folder, name, icon, job, know, program })) => {
                    let one = Newcomer { name, icon, job, know, program, leads: false };
                    respond(&mut server, &presenter.hire(session_id, folder, vec![one]).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::HireTeam { session_id, folder, agents })) => {
                    respond(&mut server, &presenter.hire(session_id, folder, agents).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::StartChat { session_id, folder, title, task, program })) => {
                    respond(&mut server, &presenter.start_chat(session_id, folder, title, task, program).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::PassLead { session_id, to })) => {
                    respond(&mut server, &presenter.pass_lead(session_id, to)).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Asked { session_id, items })) => {
                    respond(&mut server, &presenter.asked(session_id, items)).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Tell { session_id, text })) => {
                    respond(&mut server, &presenter.tell(session_id, text).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::OpenChat { folder, program, role, session, task, is_new })) => {
                    respond(&mut server, &presenter.open_chat(folder, program, role, session, task, is_new).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Say { session_id, to, text, later })) => {
                    respond(&mut server, &presenter.say(session_id, to, text, later).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Change { session_id, pid, files })) => {
                    respond(&mut server, &presenter.change(session_id, pid, files)).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Order { pids, ids })) => {
                    respond(&mut server, &presenter.order(pids, ids).await).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Rules)) => {
                    respond(&mut server, &Told { text: presenter.rules(), error: None }).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::JobDone { id })) => {
                    presenter.job_done(id);
                    return;
                }
                Ok(Incoming::Mod(message @ (ModMessage::Job(_) | ModMessage::AwaitTurn { .. }))) => {
                    let turn = match message {
                        ModMessage::Job(ask) => presenter.job(ask),
                        ModMessage::AwaitTurn { id } => presenter.await_turn(id),
                        _ => return,
                    };
                    let mut probe = [0u8; 1];
                    let turn = tokio::select! {
                        biased;
                        t = turn => t,
                        _ = server.read(&mut probe) => return, // the command was called off
                    };
                    respond(&mut server, &turn).await;
                    return;
                }
                Ok(Incoming::Mod(ModMessage::Status(status))) => {
                    presenter.status(status);
                    return;
                }
                Ok(Incoming::Mod(message @ (ModMessage::AwaitReply { .. } | ModMessage::Listen { .. }))) => {
                    let answer = match message {
                        ModMessage::Listen { session_id, warms } => presenter.listen(session_id, warms),
                        ModMessage::AwaitReply { session_id } => presenter.await_reply(session_id),
                        _ => return,
                    };
                    let mut probe = [0u8; 1];
                    let answer = tokio::select! {
                        biased;
                        a = answer => a,
                        _ = server.read(&mut probe) => return, // the session closed
                    };
                    respond(&mut server, &answer).await;
                    return;
                }
                Err(_) => return,
            };

            let fg = foreground::current_foreground();
            // A Stop hook never waits for an answer, so its disconnect means nothing. For the
            // others it means the agent was cancelled, timed out or was answered in the terminal:
            // withdraw the box instead of asking about something nobody is waiting for.
            let fire_and_forget = matches!(req.kind, RequestKind::Notification);
            let answer = handle_request(req, &cfg, fg, presenter.as_ref());
            let response = if fire_and_forget {
                answer.await
            } else {
                let mut probe = [0u8; 1];
                tokio::select! {
                    biased;
                    d = answer => d,
                    _ = server.read(&mut probe) => return,
                }
            };

            respond(&mut server, &response).await;
        });
    }
}

async fn respond<T: serde::Serialize>(
    pipe: &mut tokio::net::windows::named_pipe::NamedPipeServer, answer: &T,
) {
    use tokio::io::AsyncWriteExt;
    let mut out = Vec::new();
    if write_frame(&mut out, answer).is_ok() {
        let _ = pipe.write_all(&out).await;
        let _ = pipe.flush().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classify::Config;
    use foreground::ForegroundInfo;
    use protocol::{Decision, Request, RequestKind, Response};
    use std::future::Future;
    use std::pin::Pin;

    fn req(detail: &str) -> Request {
        Request {
            kind: RequestKind::Approval,
            project: "Mouse Alerts".into(),
            project_dir: r"C:\proj".into(),
            tool: "Bash".into(),
            summary: "s".into(),
            detail: detail.into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn sub_agent_requests_reach_the_box_only_when_asked_for() {
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let from_sub = Request { agent_id: "a1".into(), ..req("npm test") };
        let mut cfg = Config::default();
        assert_eq!(handle_request(from_sub.clone(), &cfg, None, &fp).await.decision, Decision::Ask);
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), None);
        assert_eq!(handle_request(req("npm test"), &cfg, None, &fp).await.decision, Decision::Allow);
        let in_background = Request { patient: true, ..from_sub.clone() };
        assert_eq!(handle_request(in_background, &cfg, None, &fp).await.decision, Decision::Allow); // nowhere else to ask
        cfg.subagent_alerts = true;
        assert_eq!(handle_request(from_sub, &cfg, None, &fp).await.decision, Decision::Allow);
    }

    struct FakePresenter { returns: Decision, saw_dangerous: std::sync::Mutex<Option<bool>> }
    impl Presenter for FakePresenter {
        fn present(&self, _req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
            *self.saw_dangerous.lock().unwrap() = Some(class.dangerous);
            let d = self.returns;
            Box::pin(async move { d.into() })
        }
    }

    #[tokio::test]
    async fn suppressed_when_enabled_and_project_vscode_focused() {
        // With suppress_in_vscode enabled, the box is suppressed when the matching project's
        // VS Code window is focused — you're already at the terminal, so the box is redundant.
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo {
            process_name: "Code.exe".into(),
            title: "Claude Code - Mouse Alerts - Visual Studio Code".into(),
        });
        let mut cfg = Config::default();
        cfg.suppress_in_vscode = true;
        let d = handle_request(req("npm test"), &cfg, fg, &fp).await.decision;
        assert_eq!(d, Decision::Ask); // suppressed → Ask, presenter never consulted
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), None);
    }

    #[tokio::test]
    async fn shows_box_by_default_even_in_project_vscode() {
        // Default config does NOT suppress: the box shows for every approval, even when this
        // project's VS Code window is focused. (suppress_in_vscode defaults to false.)
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo {
            process_name: "Code.exe".into(),
            title: "Claude Code - Mouse Alerts - Visual Studio Code".into(),
        });
        let d = handle_request(req("npm test"), &Config::default(), fg, &fp).await.decision;
        assert_eq!(d, Decision::Allow); // not suppressed → presenter consulted
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), Some(false));
    }

    #[tokio::test]
    async fn shows_box_when_suppress_disabled_even_in_vscode() {
        // With suppress_in_vscode explicitly off, the box shows regardless of foreground.
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo {
            process_name: "Code.exe".into(),
            title: "x — Mouse Alerts — Visual Studio Code".into(),
        });
        let mut cfg = Config::default();
        cfg.suppress_in_vscode = false;
        let d = handle_request(req("npm test"), &cfg, fg, &fp).await.decision;
        assert_eq!(d, Decision::Allow); // presented → returned the user's decision
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), Some(false));
    }

    #[tokio::test]
    async fn presents_and_returns_user_decision_when_not_suppressed() {
        let fp = FakePresenter { returns: Decision::Deny, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo { process_name: "chrome.exe".into(), title: "YouTube".into() });
        let d = handle_request(req("rm -rf build"), &Config::default(), fg, &fp).await.decision;
        assert_eq!(d, Decision::Deny);
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), Some(true)); // danger flowed to the box
    }

    #[tokio::test]
    async fn observe_is_called_before_suppression() {
        // Even when suppressed, observe() runs so the last message is cached.
        struct ObservingPresenter { seen: std::sync::Mutex<Option<String>> }
        impl Presenter for ObservingPresenter {
            fn observe(&self, req: &Request) { *self.seen.lock().unwrap() = Some(req.last_message.clone()); }
            fn present(&self, _req: Request, _c: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
                Box::pin(async { Decision::Ask.into() })
            }
        }
        let p = ObservingPresenter { seen: Default::default() };
        let mut r = req("npm test");
        r.last_message = "hello".into();
        let fg = Some(ForegroundInfo { process_name: "Code.exe".into(), title: "x — Mouse Alerts — Visual Studio Code".into() });
        let mut cfg = Config::default();
        cfg.suppress_in_vscode = true; // would suppress present(), but observe still runs
        let _ = handle_request(r, &cfg, fg, &p).await;
        assert_eq!(*p.seen.lock().unwrap(), Some("hello".to_string()));
    }

    #[tokio::test]
    async fn what_an_agent_runs_is_its_helper() {
        #[derive(Default)]
        struct Runs { quiet: std::sync::Mutex<Option<Request>>, loud: std::sync::atomic::AtomicBool }
        impl Presenter for Runs {
            fn runs(&self, req: &Request) -> Option<String> { req.started_by.contains(&7).then(|| "lead".into()) }
            fn observe(&self, _req: &Request) { self.loud.store(true, std::sync::atomic::Ordering::Relaxed); }
            fn present(&self, _req: Request, _c: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
                self.loud.store(true, std::sync::atomic::Ordering::Relaxed);
                Box::pin(async { Decision::Ask.into() })
            }
            fn present_quietly(&self, req: Request, _c: Classification) -> Pin<Box<dyn Future<Output = Response> + Send>> {
                *self.quiet.lock().unwrap() = Some(req);
                Box::pin(async { Decision::Allow.into() })
            }
        }
        let its = |kind| Request { kind, session_id: "own".into(), program: "Codex".into(), started_by: vec![9, 7], ..req("npm test") };
        let p = Runs::default();
        handle_request(its(RequestKind::Notification), &Config::default(), None, &p).await;
        assert!(p.quiet.lock().unwrap().is_none() && !p.loud.load(std::sync::atomic::Ordering::Relaxed));
        handle_request(its(RequestKind::Approval), &Config::default(), None, &p).await;
        let asked = p.quiet.lock().unwrap().take().unwrap();
        assert_eq!((asked.session_id.as_str(), asked.agent_id.as_str(), asked.helper.as_str()), ("lead", "own", "Codex"));
        assert!(!p.loud.load(std::sync::atomic::Ordering::Relaxed));
        handle_request(Request { started_by: vec![9], ..its(RequestKind::Notification) }, &Config::default(), None, &p).await;
        assert!(p.loud.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn suppress_notification_only_for_notification_with_flag_and_bg() {
        use protocol::RequestKind::*;
        assert!(suppress_notification(Notification, true, true));
        assert!(!suppress_notification(Notification, true, false)); // flag off
        assert!(!suppress_notification(Notification, false, true)); // no background task
        assert!(!suppress_notification(Approval, true, true));      // not a notification
        assert!(!suppress_notification(Question, true, true));      // not a notification
    }

    #[test]
    fn auto_pause_only_for_qualifying_kinds_when_enabled() {
        use protocol::RequestKind::*;
        assert!(should_auto_pause(Question, true, false));
        assert!(!should_auto_pause(Notification, true, false));  // notifications pause on OK click, not appearance
        assert!(!should_auto_pause(Approval, true, false));      // approvals never auto-pause
        assert!(!should_auto_pause(Question, false, false));     // pause disabled
        assert!(!should_auto_pause(Question, true, true));       // game mode master-suppresses
    }

    #[tokio::test]
    async fn suppresses_notification_when_background_tasks_pending() {
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let req = Request {
            kind: RequestKind::Notification,
            project: "p".into(), project_dir: "d".into(), tool: String::new(),
            summary: "Claude is waiting for you".into(), has_background_tasks: true,
            ..Default::default()
        };
        let cfg = Config::default(); // suppress_on_background_tasks defaults true
        let d = handle_request(req, &cfg, None, &fp).await.decision;
        assert_eq!(d, Decision::Ask); // suppressed → Ask, presenter never consulted
    }
}
