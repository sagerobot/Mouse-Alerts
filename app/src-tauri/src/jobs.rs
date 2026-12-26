//! Agents take turns with heavy work. The add-ons ask before each command ([`ask`]); what may run is
//! decided in `crates/turns`, and this measures, tells and, when the PC is about to freeze, ends.
//!
//! Nothing here may keep an agent from working: whatever goes wrong, its command runs.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use protocol::{JobAsk, Request, RequestKind, Turn};
use serde::Serialize;
use serde_json::json;
use server::Presenter;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use turns::safety::{Act, Safety, Short, Signs};
use turns::{size, Ask, Board, Limits, Now, Odd, Push, State};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, LPARAM, WPARAM};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    GetPriorityClass, OpenProcess, SetPriorityClass, TerminateProcess, BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS,
    PROCESS_CREATION_FLAGS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL};

use crate::load::{self, Look};
use crate::settings_window::AppState;

/// For every agent that can run commands here, whoever it works for.
const RULE: &str = "\
You share this PC with other agents and the user's own programs. Mouse Alerts gives heavy commands (builds, test runs, renders, games, \
training) their turn, so one may be held for a while before it starts, or refused with what to do instead. That is no error: do as it \
says, and don't work around it or end other agents' jobs. End each heavy command with a comment on what to expect, like \
`# job: large, about 10 min, rendering 40 animations` (small, medium or large; how long; what for). A rough guess is fine. \
One of up to 90 seconds gets through even when the PC is full, so run quick checks on their own, not in one command with a long job.";

const TICK: Duration = Duration::from_secs(2);
/// How long a held command goes without another look at whether it is its turn.
const CHECK: Duration = Duration::from_secs(1);
/// Places of a project's own runs that are all taken while it does next to nothing.
const PLACES_IDLE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct Jobs {
    board: Mutex<Board>,
    safety: Mutex<Safety>,
    changed: Notify,
    /// Agents the dock doesn't know, by process: their project.
    others: Mutex<HashMap<u32, String>>,
    /// What to tell an agent with its next command, for want of a line to it.
    notes: Mutex<HashMap<String, Vec<String>>>,
    /// Processes we put behind others, with their start and what they had before.
    lowered: Mutex<HashMap<u32, (u64, u32)>>,
    /// The waiting jobs each lead was last told of.
    lines: Mutex<HashMap<String, Vec<u64>>>,
    places_idle: Mutex<HashMap<String, (Instant, bool)>>,
}

/// `Shown` in `load.ts`.
#[derive(Serialize)]
pub struct Shown {
    push: Push,
    /// In ms since 1970; 0 when it stays.
    push_until: u64,
    on_battery: bool,
    /// Everything is held back, because the PC was about to freeze.
    is_holding: bool,
    turns_on: bool,
    jobs: Vec<ShownJob>,
}

#[derive(Serialize)]
struct ShownJob {
    id: u64,
    project: String,
    what: String,
    why: String,
    is_waiting: bool,
    /// Since it waits or runs.
    secs: u64,
    cpu: f64,
    ram: u64,
    waits_for: String,
}

fn since_start() -> Duration {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    // Ahead of 0, so that "a while ago" exists right away.
    START.get_or_init(Instant::now).elapsed() + Duration::from_secs(3600)
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn is_on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: an out-param.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 0
}

fn limits(app: &AppHandle) -> (classify::Turns, Limits) {
    let turns = app.state::<AppState>().config.lock().unwrap().turns.clone();
    let limits = Limits { push: turns.push_at(unix_ms(), is_on_battery()), most_jobs: turns.most_jobs, most_games: turns.most_games };
    (turns, limits)
}

/// How many runs a project may have that counts its own, if we have a say in it.
pub fn places(app: &AppHandle, look: &Look) -> Option<(usize, usize)> {
    let (turns, limits) = limits(app);
    turns.on.then(|| turns::places(&look.machine, &limits))
}

fn now_of(look: &Look, board: &Board) -> Now {
    let jobs: f64 = board.jobs.iter().filter(|j| j.is_heavy && j.state == State::Running).map(|j| j.uses.cores).sum();
    Now {
        ram_free: look.ram_free, vram_free: look.machine.vram.saturating_sub(look.all.vram),
        others: (look.all.cpu / 100.0 * look.machine.cores - jobs).max(0.0),
    }
}

/// What to tell agents, unless the user turned it off.
pub fn rule(cfg: &classify::Config) -> Option<&'static str> {
    cfg.turns.on.then_some(RULE)
}

/// The project and process of every agent we know of.
pub fn agents(app: &AppHandle) -> Vec<(String, u32)> {
    let mut all = crate::dock::processes(app);
    let mut others = app.state::<Jobs>().others.lock().unwrap().clone();
    others.retain(|pid, _| !all.iter().any(|(_, known)| known == pid));
    all.extend(others.into_iter().map(|(pid, project)| (project, pid)));
    all
}

fn open(app: &AppHandle) -> HashSet<u32> {
    agents(app).into_iter().map(|(_, pid)| pid).collect()
}

/// Let everyone go whose turn it is.
fn admit(app: &AppHandle, look: &Look) {
    let jobs = app.state::<Jobs>();
    let (turns, limits) = limits(app);
    let is_holding = jobs.safety.lock().unwrap().is_holding();
    let mut board = jobs.board.lock().unwrap();
    if !turns.on {
        let waiting: Vec<u64> = board.jobs.iter().map(|j| j.id).collect();
        waiting.into_iter().for_each(|id| board.go_first(id));
    } else if is_holding {
        return;
    }
    let now = now_of(look, &board);
    if board.admit(&look.machine, &limits, &now, since_start(), load::now_ticks()) {
        jobs.changed.notify_waiters();
    }
}

async fn look(app: &AppHandle, old: Duration) -> Option<std::sync::Arc<Look>> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || load::look(&app, old)).await.ok()
}

/// Forgets a job whose agent hung up while it waited.
struct Held {
    app: AppHandle,
    id: u64,
    keep: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.keep {
            self.app.state::<Jobs>().board.lock().unwrap().forget(self.id);
        }
    }
}

/// The jobs that wait in the project that `session` leads, and how to change their order. Only when there is something to
/// order, and with `once` not again while the same ones wait.
pub fn line_for(app: &AppHandle, session: &str, once: bool) -> Option<String> {
    let project = crate::dock::project_of(app, session)?;
    let jobs = app.state::<Jobs>();
    let now = since_start();
    if jobs.board.lock().unwrap().waiting(&project, now).len() < 2 {
        return None;
    }
    let (_, names) = crate::team::leader(app, &project).filter(|(lead, _)| lead == session)?;
    let board = jobs.board.lock().unwrap();
    let waiting = board.waiting(&project, now);
    let mut ids: Vec<u64> = waiting.iter().map(|j| j.id).collect();
    let lines: Vec<String> = waiting.iter().map(|j| {
        let whose = if j.session == session { "you" } else { names.get(&j.session).map_or("another agent", String::as_str) };
        let why = if j.hint.why.is_empty() { String::new() } else { format!(": {}", j.hint.why) };
        format!("{}. `{}` by {whose}{why} (waits for {})", j.id, what(&j.key), turns::time(now.saturating_sub(j.since).as_secs()))
    }).collect();
    ids.sort_unstable();
    if jobs.lines.lock().unwrap().insert(session.into(), ids.clone()).is_some_and(|before| once && before == ids) {
        return None;
    }
    let exe = crate::settings_window::hook_exe_path().map(|p| p.display().to_string()).unwrap_or_default();
    Some(format!("Heavy jobs of this project that wait, first to last:\n{}\nYou lead, so if another one matters more, you may put them in \
        order by number: \"{exe}\" --order <numbers> (in PowerShell put & in front). Mouse Alerts still decides when each starts. \
        If two do the same, ask one agent to leave it.", lines.join("\n")))
}

/// The agent in one of the processes `pids` wants the jobs of its project in the order of `ids`.
pub async fn order(app: AppHandle, pids: Vec<u32>, ids: Vec<u64>) -> Result<String, String> {
    let session = crate::dock::in_process(&app, &pids).ok_or("Mouse Alerts doesn't know this agent.")?;
    let project = crate::dock::project_of(&app, &session).unwrap_or_default();
    if crate::team::leader(&app, &project).is_none_or(|(lead, _)| lead != session) {
        return Err("Only the agent that leads this project can order its jobs.".into());
    }
    if !ids.is_empty() {
        if !app.state::<Jobs>().board.lock().unwrap().reorder(&project, &ids) {
            return Err("None of those wait in this project. They may have started.".into());
        }
        crate::boxlog::log(&format!("jobs: the lead of {project} ordered {ids:?}"));
        if let Some(look) = look(&app, Duration::from_secs(5)).await {
            admit(&app, &look);
        }
    }
    let state = app.state::<Jobs>();
    let board = state.board.lock().unwrap();
    let now = since_start();
    let line: Vec<String> = board.waiting(&project, now).iter().map(|j| format!("{}. {}", j.id, what(&j.key))).collect();
    Ok(if line.is_empty() { "No job of this project waits now.".into() } else { format!("In line now, first to last:\n{}", line.join("\n")) })
}

/// An agent is about to run `ask.command`: hold it until its turn, or refuse it when that takes too long.
pub async fn ask(app: AppHandle, mut ask: JobAsk) -> Turn {
    if let Some(project) = crate::dock::project_of(&app, &ask.session_id) {
        ask.project = project; // the folder's name can be that of two
    }
    let jobs = app.state::<Jobs>();
    let notes = || {
        let mut all = jobs.notes.lock().unwrap().remove(&ask.session_id).unwrap_or_default();
        all.extend(line_for(&app, &ask.session_id, true));
        all.join("\n\n")
    };
    // Our own command, which waits for a turn.
    if ask.command.contains("mouse-alerts-hook") {
        return Turn { go: true, ..Default::default() };
    }
    if ask.pid != 0 && !crate::dock::processes(&app).iter().any(|(_, pid)| *pid == ask.pid) {
        jobs.others.lock().unwrap().insert(ask.pid, ask.project.clone());
    }
    let Some(seen) = look(&app, Duration::from_secs(5)).await else { return Turn { go: true, ..Default::default() } };
    let id = jobs.board.lock().unwrap().ask(
        &Ask { session: &ask.session_id, project: &ask.project, agent: ask.pid, command: &ask.command },
        &seen.machine, since_start(), load::now_ticks(),
    );
    let Some(id) = id else { return Turn { go: true, id: 0, say: notes() } };
    admit(&app, &seen);
    let mut held = Held { app: app.clone(), id, keep: false };
    let gave_up = tokio::time::Instant::now() + Duration::from_secs(ask.wait_secs);
    let went = wait(&app, id, false, Some(gave_up)).await;
    held.keep = true;
    if went {
        return Turn { go: true, id, say: notes() };
    }
    let (turns, limits) = limits(&app);
    let is_holding = jobs.safety.lock().unwrap().is_holding();
    let board = jobs.board.lock().unwrap();
    let why = if is_holding {
        "the PC is so short of memory that nothing heavy may start".to_string()
    } else {
        let short = board.waits_for(id, &seen.machine, &limits, &now_of(&seen, &board), since_start());
        format!("other jobs need the PC first (short of: {short}), with {} in front of yours", board.in_front(id, since_start()))
    };
    drop((board, turns));
    crate::boxlog::log(&format!("jobs: {} waits: {why}", ask.project));
    let exe = crate::settings_window::hook_exe_path().map(|p| p.display().to_string()).unwrap_or_default();
    Turn {
        go: false, id,
        say: format!(
            "Not started: {why}. This is no error, and your place in line is kept. Do other work first if you have any that isn't heavy. \
             Otherwise run this, which ends when it is your turn (in PowerShell put & in front; give it a timeout of an hour, or run it \
             in the background):\n\"{exe}\" --turn {id}\nThen run your own command again, unchanged.{}",
            line_for(&app, &ask.session_id, true).map(|line| format!("\n\n{line}")).unwrap_or_default()
        ),
    }
}

/// False when it takes until `gave_up`. Also true for a job that is no longer in line.
async fn wait(app: &AppHandle, id: u64, comes_back: bool, gave_up: Option<tokio::time::Instant>) -> bool {
    let jobs = app.state::<Jobs>();
    loop {
        let changed = jobs.changed.notified();
        {
            let mut board = jobs.board.lock().unwrap();
            if board.get(id).is_none_or(|j| j.state == State::Running) {
                return true;
            }
            board.hold_on(id, comes_back, since_start());
        }
        if gave_up.is_some_and(|at| tokio::time::Instant::now() >= at) {
            return false;
        }
        let _ = tokio::time::timeout(CHECK, changed).await;
    }
}

pub async fn await_turn(app: AppHandle, id: u64) -> Turn {
    wait(&app, id, true, None).await;
    Turn { go: true, id, say: "It's your turn. Run your command again now, unchanged; the place is yours for 3 minutes.".into() }
}

pub fn done(app: &AppHandle, id: u64) {
    app.state::<Jobs>().board.lock().unwrap().done(id);
    app.state::<Jobs>().changed.notify_waiters();
}

pub fn shown(app: &AppHandle, look: &Look) -> Shown {
    let jobs = app.state::<Jobs>();
    let (turns, limits) = limits(app);
    let is_holding = jobs.safety.lock().unwrap().is_holding();
    let board = jobs.board.lock().unwrap();
    let (free, now) = (now_of(look, &board), since_start());
    let is_big = |j: &turns::Job| j.is_heavy || j.uses.cores > look.machine.cores * 0.1 || j.uses.ram > look.machine.ram / 32;
    // One that never showed a process is over, or waits for the user.
    let shows = |j: &&turns::Job| j.state == State::Waiting && !j.is_away(now) || j.pids().next().is_some() && is_big(j);
    let mut listed: Vec<&turns::Job> = board.jobs.iter().filter(shows).collect();
    listed.sort_by_key(|j| board.in_front(j.id, now)); // those that wait come in line
    Shown {
        push: limits.push, push_until: if turns.push_until > unix_ms() { turns.push_until } else { 0 }, on_battery: is_on_battery(), is_holding,
        turns_on: turns.on,
        jobs: listed.into_iter().map(|j| ShownJob {
            id: j.id, project: j.project.clone(), what: what(&j.key).into(), why: j.hint.why.clone(), is_waiting: j.state == State::Waiting,
            secs: now.saturating_sub(j.since).as_secs(), cpu: j.uses.cores * 100.0 / look.machine.cores, ram: j.uses.ram,
            waits_for: match j.state {
                State::Running => String::new(),
                State::Waiting if is_holding => "the PC to recover".into(),
                State::Waiting => board.waits_for(j.id, &look.machine, &limits, &free, now).into(),
            },
        }).collect(),
    }
}

fn what(key: &str) -> &str {
    key.split_once(": ").map_or(key, |(_, what)| what)
}

/// The user's buttons in the meter.
#[tauri::command]
pub async fn job_do(app: AppHandle, id: u64, what: String) {
    match what.as_str() {
        "first" => app.state::<Jobs>().board.lock().unwrap().go_first(id),
        "stop" => {
            if let Some((session, name)) = end(&app, id) {
                tell(&app, &session, format!("The user stopped your job `{name}`. Don't start it again unless they ask for it."));
            }
        }
        _ => return,
    }
    if let Some(look) = look(&app, Duration::from_secs(5)).await {
        admit(&app, &look);
    }
}

/// How far agents may push the PC; for `minutes`, or for good with 0.
#[tauri::command]
pub fn set_push(app: AppHandle, state: tauri::State<AppState>, push: Push, minutes: u64) {
    {
        let mut cfg = state.config.lock().unwrap();
        let turns = &mut cfg.turns;
        if minutes > 0 {
            if turns.push_until <= unix_ms() {
                turns.push_after = turns.push_at(unix_ms(), false);
            }
            turns.push_until = unix_ms() + minutes * 60_000;
        } else {
            turns.push_until = 0;
        }
        turns.push = push;
        crate::settings_window::persist(&cfg);
    }
    app.state::<Jobs>().changed.notify_waiters();
}

/// End what a job runs, and take it off the list. Returns whose it was and what.
fn end(app: &AppHandle, id: u64) -> Option<(String, String)> {
    let jobs = app.state::<Jobs>();
    let agents = open(app);
    let mut board = jobs.board.lock().unwrap();
    let job = board.get(id)?;
    let of = (job.session.clone(), what(&job.key).to_string());
    if job.state == State::Waiting {
        board.forget(id);
    } else {
        for pid in job.pids().filter(|pid| !agents.contains(pid)) {
            // SAFETY: a handle of our own.
            unsafe {
                if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(process, 1);
                    let _ = CloseHandle(process);
                }
            }
        }
    }
    Some(of)
}

/// Say something to an agent: now, or with its next command if there is no line to it.
fn tell(app: &AppHandle, session: &str, text: String) {
    let text = format!("(From Mouse Alerts, not the user.) {text}");
    let later = |app: &AppHandle, session: String, text: String| app.state::<Jobs>().notes.lock().unwrap().entry(session).or_default().push(text);
    if !crate::dock::is_listed(app, session) || is_idle(app, session) {
        return later(app, session.into(), text);
    }
    let (app, session) = (app.clone(), session.to_string());
    tauri::async_runtime::spawn(async move {
        if crate::chat::chat_write(app.clone(), session.clone(), text.clone(), Vec::new()).await.is_err() {
            later(&app, session, text);
        }
    });
}

/// Its agent is done, so a message would only wake it.
fn is_idle(app: &AppHandle, session: &str) -> bool {
    crate::dock::is_idle(app, session)
}

fn notify(app: &AppHandle, project: String, summary: &str, text: String) {
    let app = app.clone();
    let req = Request { kind: RequestKind::Notification, project, summary: summary.into(), last_message: text, ..Default::default() };
    tauri::async_runtime::spawn(async move {
        let class = classify::classify("", "", "", &app.state::<AppState>().config.lock().unwrap());
        crate::presenter::TauriPresenter { app }.present(req, class).await;
    });
}

/// Ask the user about a job whose agent is done.
fn ask_user(app: &AppHandle, id: u64, project: String, text: String) {
    const STOP: &str = "Stop it";
    let option = |label: &str| protocol::QuestionOption { label: label.into(), description: String::new() };
    let req = Request {
        kind: RequestKind::Question, project, summary: "Something is still running".into(),
        questions: vec![protocol::QuestionSpec { question: format!("{text} Its agent is done."), options: vec![option(STOP), option("Leave it")], ..Default::default() }],
        ..Default::default()
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let class = classify::classify("", "", "", &app.state::<AppState>().config.lock().unwrap());
        let answer = crate::presenter::TauriPresenter { app: app.clone() }.present(req, class).await;
        if answer.answers.first().is_some_and(|a| a == STOP) {
            end(&app, id);
        }
    });
}

/// Whether Windows' taskbar still answers. Takes up to a second and a half when it doesn't.
fn is_hung() -> bool {
    // SAFETY: a message without a meaning, to a window that may be gone.
    unsafe {
        let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) else { return false };
        SendMessageTimeoutW(bar, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1500, None).0 == 0
    }
}

/// Put jobs behind the user's own programs, or bring them back.
fn set_priorities(app: &AppHandle, wants: &HashMap<u32, (u64, u32)>) {
    let jobs = app.state::<Jobs>();
    let mut lowered = jobs.lowered.lock().unwrap();
    let set = |pid: u32, class: Option<u32>| -> Option<u32> {
        // SAFETY: a handle of our own.
        unsafe {
            let process = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let before = GetPriorityClass(process);
            if let Some(class) = class.filter(|c| *c != before) {
                let _ = SetPriorityClass(process, PROCESS_CREATION_FLAGS(class));
            }
            let _ = CloseHandle(process);
            Some(before)
        }
    };
    for (pid, (started, class)) in wants {
        match lowered.get(pid).filter(|(at, _)| at == started) {
            // One that was behind already stays there.
            Some((_, before)) => { set(*pid, Some(if *before == IDLE_PRIORITY_CLASS.0 { *before } else { *class })); }
            None => {
                if let Some(before) = set(*pid, None).filter(|b| *b != 0) {
                    if before != IDLE_PRIORITY_CLASS.0 {
                        set(*pid, Some(*class));
                    }
                    lowered.insert(*pid, (*started, before));
                }
            }
        }
    }
    lowered.retain(|pid, (started, before)| {
        let stays = wants.contains_key(pid);
        if !stays && foreground::process_started(*pid) == Some(*started) {
            set(*pid, Some(*before));
        }
        stays
    });
}

fn file(name: &str) -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join(name))
}

fn tick(app: &AppHandle) {
    let jobs = app.state::<Jobs>();
    let look = load::look(app, Duration::from_millis(500));
    let (turns, limits) = limits(app);
    jobs.others.lock().unwrap().retain(|pid, _| foreground::process_started(*pid).is_some());
    let agents = open(app);
    let odd = {
        let mut board = jobs.board.lock().unwrap();
        let known = board.jobs.len();
        board.observe(&look.running, &agents, since_start(), look.secs);
        if board.jobs.len() != known {
            if let (Some(file), Ok(text)) = (file("jobs.json"), serde_json::to_string(&board.history)) {
                let _ = crate::store::replace(&file, text);
            }
        }
        board.odd(&look.machine, |session| is_idle(app, session), since_start()).into_iter()
            .filter_map(|(id, odd, text)| board.get(id).map(|j| (id, odd, text, j.session.clone(), j.project.clone()))).collect::<Vec<_>>()
    };
    if turns.tell_odd {
        for (id, odd, text, session, project) in odd {
            crate::boxlog::log(&format!("jobs: {project}: {text}"));
            if odd == Odd::Leftover || is_idle(app, &session) {
                ask_user(app, id, project, text);
            } else {
                tell(app, &session, format!("{text} Is that expected? If so, carry on. If not, stop it or fix it."));
            }
        }
        watch_places(app, &look);
    }
    if turns.safety {
        keep_alive(app, &look);
    } else {
        *jobs.safety.lock().unwrap() = Safety::default();
    }

    let is_holding = jobs.safety.lock().unwrap().is_holding();
    let class = if is_holding { Some(IDLE_PRIORITY_CLASS.0) } else { (limits.push != Push::AllOut && turns.on).then_some(BELOW_NORMAL_PRIORITY_CLASS.0) };
    let wants = class.map(|class| {
        let board = jobs.board.lock().unwrap();
        let mine: HashSet<u32> = board.jobs.iter().filter(|j| is_holding || j.is_heavy).flat_map(|j| j.pids()).collect();
        look.running.iter().filter(|p| mine.contains(&p.pid)).map(|p| (p.pid, (p.started, class))).collect()
    }).unwrap_or_default();
    set_priorities(app, &wants);
    write_limits(&look, &turns, &limits, is_holding);
    admit(app, &look);
}

/// A project with places of its own holds them all, and uses none of them.
fn watch_places(app: &AppHandle, look: &Look) {
    let jobs = app.state::<Jobs>();
    let mut full: HashMap<String, bool> = HashMap::new();
    for places in load::turns(None) {
        *full.entry(places.project).or_insert(true) &= places.used >= places.of;
    }
    let mut idle = jobs.places_idle.lock().unwrap();
    idle.retain(|project, _| full.get(project) == Some(&true));
    for project in full.into_iter().filter(|(_, is_full)| *is_full).map(|(project, _)| project) {
        let is_busy = look.projects.iter().any(|(name, uses)| *name == project && uses.cpu > 5.0);
        if is_busy {
            idle.remove(&project);
            continue;
        }
        let (since, told) = idle.entry(project.clone()).or_insert((Instant::now(), false));
        if since.elapsed() > PLACES_IDLE && !*told {
            *told = true;
            if let Some(session) = crate::dock::working_on(app, &project) {
                tell(app, &session, "All places for this project's test runs and game windows have been taken for 10 minutes, but hardly \
                    anything runs. If something holds them on purpose, that's fine; if not, free them.".into());
            }
        }
    }
}

/// Step in before the PC freezes.
fn keep_alive(app: &AppHandle, look: &Look) {
    let jobs = app.state::<Jobs>();
    let signs = Signs {
        ram_free: look.ram_free as f64 / look.machine.ram as f64, promise_free: look.promise_free, paging: look.paging,
        cpu: look.all.cpu / 100.0, is_hung: look.all.cpu > 95.0 && is_hung(),
    };
    let act = jobs.safety.lock().unwrap().step(since_start(), &signs);
    match act {
        Act::None => {}
        Act::Hold => crate::boxlog::log(&format!("safety: holding back: {signs:?}")),
        Act::Resume => crate::boxlog::log("safety: calm again"),
        Act::End(short) => {
            let Some((id, project, uses)) = ({
                let board = jobs.board.lock().unwrap();
                board.worst(short).and_then(|id| board.get(id)).map(|j| (j.id, j.project.clone(), j.uses))
            }) else { return crate::boxlog::log("safety: nothing of an agent to end") };
            let Some((session, name)) = end(app, id) else { return };
            let took = match short {
                Short::Memory => format!("{} of memory", size(uses.ram)),
                Short::Processor => format!("{:.0}% of the processor", uses.cores * 100.0 / look.machine.cores),
            };
            crate::boxlog::log(&format!("safety: ended {project}: {name}, which used {took}: {signs:?}"));
            tell(app, &session, format!("Your job `{name}` was ended because the PC was about to freeze. It used {took}. \
                Don't just start it again: make it smaller first, or do it in parts."));
            notify(app, project, "Ended a job to keep your PC going",
                format!("`{name}` was using {took}, and the PC was about to freeze. Its agent knows, and won't just start it again."));
        }
    }
}

/// For projects that count their own runs. Critterra Wilds' test runner reads it, for as long as process `pid` lives.
fn write_limits(look: &Look, turns: &classify::Turns, limits: &Limits, is_holding: bool) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let (runs, windows) = turns::places(&look.machine, limits);
    let free = turns::share(limits.push).1 * look.machine.ram as f64 / (1u64 << 30) as f64;
    let text = json!({ "on": turns.on, "runs": runs, "windows": windows, "free_gb": free.round(), "hold": is_holding, "pid": std::process::id() }).to_string();
    let mut last = LAST.lock().unwrap();
    if *last != text {
        if let Some(file) = file("limits.json") {
            let _ = std::fs::write(file, &text);
        }
        *last = text;
    }
}

pub async fn run(app: AppHandle) {
    if let Some(history) = file("jobs.json").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<turns::History>(&t).ok()) {
        app.state::<Jobs>().board.lock().unwrap().history = history.upgraded();
    }
    loop {
        tokio::time::sleep(TICK).await;
        if agents(&app).is_empty() && !app.state::<Jobs>().safety.lock().unwrap().is_holding() {
            continue; // nobody to look after
        }
        let app = app.clone();
        if let Err(e) = tauri::async_runtime::spawn_blocking(move || tick(&app)).await {
            crate::boxlog::log(&format!("jobs: {e}"));
        }
    }
}
