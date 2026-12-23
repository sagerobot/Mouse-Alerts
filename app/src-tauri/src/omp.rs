//! The OMP sessions that run without a terminal. Each has a host (`host.rs`) that keeps it alive; this talks
//! to them: starts and ends them, sends what the user writes, and follows what the agent says as it says it.
//! Alerts, questions and most approvals come from our extension inside OMP, as they do in a terminal.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use protocol::{AgentState, AgentStatus, Decision, QuestionOption, QuestionSpec, Request, RequestKind};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::{mpsc, oneshot, Notify};

use crate::host::{END, FLAG, PIPE};
use crate::settings_window::AppState;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long a new host may take to answer, and OMP to start up in it.
const CONNECT: Duration = Duration::from_secs(20);
const START: Duration = Duration::from_secs(60);
/// Some commands wait for a model, like `/compact`; those report how it went by themselves.
const ANSWER: Duration = Duration::from_secs(45);
const LEAVE: Duration = Duration::from_secs(20);
/// Draw what comes in no more often than this.
const FRAME: Duration = Duration::from_millis(80);
/// How long our extension may take to list an approval that OMP asks us about too.
const LISTED: Duration = Duration::from_millis(1500);
const OUTPUT_CHARS: usize = 1500;
const MOST_NOTES: usize = 20;

#[derive(Default)]
pub struct Omps(Mutex<Vec<Arc<Omp>>>);

struct Omp {
    /// The session it was started with; its host's pipe is called after it.
    key: String,
    folder: String,
    to: mpsc::UnboundedSender<String>,
    calls: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    live: Mutex<Live>,
    /// Questions of OMP itself that the user is being asked, by its id.
    asking: Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>,
    changed: Notify,
}

/// What the chat shows of a running session besides its file: `Live` in `controls.ts`.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Live {
    session: String,
    name: String,
    provider: String,
    model: String,
    model_name: String,
    /// How hard it thinks, and what it can be set to.
    level: String,
    levels: Vec<String>,
    /// How full its memory of the conversation is, in percent.
    context: f64,
    working: bool,
    compacting: bool,
    /// What it is saying now, until that is in the file.
    text: String,
    thought: String,
    /// Which message that is, counting up.
    message: u64,
    done: bool,
    /// The end of what the tool at work has put out.
    output: String,
    commands: Vec<Value>,
    notes: Vec<Note>,
}

/// Something OMP itself tells the user.
#[derive(Clone, Serialize)]
struct Note {
    id: u64,
    text: String,
    failed: bool,
}

impl Live {
    fn note(&mut self, text: &str, failed: bool) {
        static NOTES: AtomicU64 = AtomicU64::new(1);
        let text = plain(text);
        if !text.is_empty() {
            self.notes.push(Note { id: NOTES.fetch_add(1, Ordering::Relaxed), text, failed });
            self.notes.drain(..self.notes.len().saturating_sub(MOST_NOTES));
        }
    }

    fn state(&mut self, state: &Value) {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        self.session = text(&state["sessionId"]);
        self.name = text(&state["sessionName"]);
        self.provider = text(&state["model"]["provider"]);
        self.model = text(&state["model"]["id"]);
        self.model_name = state["model"]["name"].as_str().map_or_else(|| self.model.clone(), str::to_string);
        self.level = text(&state["configuredThinkingLevel"]);
        self.levels = state["thinkingLevels"].as_array().into_iter().flatten().map(text).collect();
        self.context = state["contextUsage"]["percent"].as_f64().unwrap_or_default();
        self.working = state["isStreaming"] == true;
        self.compacting = state["isCompacting"] == true;
    }

    /// Take in what happened. True if the state has to be asked for again.
    fn event(&mut self, event: &Value) -> bool {
        let is_agents = event["message"]["role"] == "assistant";
        match event["type"].as_str().unwrap_or_default() {
            "agent_start" => {
                self.working = true;
                self.output.clear();
            }
            "agent_end" => {
                self.output.clear();
                self.working = event["isTerminal"] == false && event["yielded"] != true;
                return true;
            }
            "message_start" if is_agents => {
                self.message += 1;
                self.done = false;
                self.text.clear();
                self.thought.clear();
            }
            "message_update" if self.message > 0 => {
                let what = &event["assistantMessageEvent"];
                let delta = what["delta"].as_str().unwrap_or_default();
                match what["type"].as_str().unwrap_or_default() {
                    "text_start" if !self.text.is_empty() => self.text.push_str("\n\n"),
                    "text_delta" => self.text.push_str(delta),
                    "thinking_start" => self.thought.clear(),
                    "thinking_delta" => self.thought.push_str(delta),
                    _ => {}
                }
            }
            "message_end" if is_agents => {
                self.done = true;
                self.thought.clear();
            }
            "tool_execution_start" | "tool_execution_end" => self.output.clear(),
            "tool_execution_update" => {
                let parts = event["partialResult"]["content"].as_array();
                let all: String = parts.into_iter().flatten().filter_map(|p| p["text"].as_str()).collect();
                let from = all.char_indices().rev().nth(OUTPUT_CHARS).map_or(0, |(i, _)| i);
                self.output = plain(&all[from..]);
            }
            "manual_compaction_start" | "auto_compaction_start" => self.compacting = true,
            "manual_compaction_end" | "auto_compaction_end" => {
                self.compacting = false;
                self.note(event["errorMessage"].as_str().unwrap_or("Made room in its memory of this chat."), event["errorMessage"].is_string());
                return true;
            }
            "auto_retry_start" => self.note(&format!("Trying again: {}", event["errorMessage"].as_str().unwrap_or("something went wrong")), true),
            "notice" => self.note(event["message"].as_str().unwrap_or_default(), event["level"] == "error"),
            "command_output" => {
                self.note(event["text"].as_str().or(event["output"].as_str()).unwrap_or_default(), false);
                return true;
            }
            "available_commands_update" => self.commands = event["commands"].as_array().cloned().unwrap_or_default(),
            "model_changed" | "thinking_level_changed" | "session_info_update" | "config_update" => return true,
            _ => {}
        }
        false
    }
}

/// `text` without the colors of a terminal.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next() == Some('[') {
            chars.by_ref().find(|c| c.is_ascii_alphabetic());
        }
    }
    out.trim().to_string()
}

impl Omp {
    async fn call(&self, kind: &str, mut args: Value, within: Duration) -> Result<Value, String> {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        let id = format!("ma-{}-{}", std::process::id(), CALLS.fetch_add(1, Ordering::Relaxed));
        args["id"] = json!(id);
        args["type"] = json!(kind);
        let (tx, rx) = oneshot::channel();
        self.calls.lock().unwrap().insert(id.clone(), tx);
        let _ = self.to.send(args.to_string());
        let answer = tokio::time::timeout(within, rx).await;
        self.calls.lock().unwrap().remove(&id);
        let answer = answer.map_err(|_| "OMP doesn't answer.")?.map_err(|_| "That agent has stopped.")?;
        if answer["success"] == true {
            return Ok(answer["data"].clone());
        }
        Err(answer["error"].as_str().unwrap_or("OMP refused that.").to_string())
    }

    async fn look(&self) -> Result<(), String> {
        let state = self.call("get_state", json!({}), START).await?;
        self.live.lock().unwrap().state(&state);
        self.changed.notify_one();
        Ok(())
    }

    fn session(&self) -> String {
        let live = self.live.lock().unwrap();
        if live.session.is_empty() { self.key.clone() } else { live.session.clone() }
    }
}

fn find(app: &AppHandle, session: &str) -> Option<Arc<Omp>> {
    app.state::<Omps>().0.lock().unwrap().iter().find(|o| o.key == session || o.session() == session).cloned()
}

/// Whether `session` runs here, without a terminal.
pub fn has(app: &AppHandle, session: &str) -> bool {
    find(app, session).is_some()
}

/// The folder `session` was started in, if it runs here.
pub fn folder(app: &AppHandle, session: &str) -> Option<String> {
    find(app, session).map(|o| o.folder.clone())
}

// ---- finding programs ----

/// The program `name`, as a terminal would find it, or where its installer puts it.
pub fn program(name: &str) -> Option<PathBuf> {
    let file = format!("{name}.exe");
    let home = dirs::home_dir().unwrap_or_default();
    let usual = [format!("AppData/Local/{name}"), format!("AppData/Local/{name}/bin"), ".bun/bin".into(), ".local/bin".into()];
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .chain(usual.iter().map(|dir| home.join(dir)))
        .map(|dir| dir.join(&file)).find(|f| f.is_file())
}

/// A copy of this program to run hosts from: the original has to be free to be replaced.
fn host_program() -> Result<PathBuf, String> {
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let about = own.metadata().map_err(|e| e.to_string())?;
    let made = about.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let dir = dirs::config_dir().ok_or("no settings folder")?.join("mouse-alerts").join("bin");
    let copy = dir.join(format!("mouse-alerts-agent-{made}-{}.exe", about.len()));
    if copy.metadata().is_ok_and(|m| m.len() == about.len()) {
        return Ok(copy);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(old.path()); // one that runs stays
    }
    std::fs::copy(&own, &copy).map_err(|e| e.to_string())?;
    Ok(copy)
}

/// What an agent's own terminal set for the programs in it, had this app been started from there.
fn is_from_an_agent(variable: &str) -> bool {
    variable != "PI_CODING_AGENT_DIR" && ["PI_", "OMP", "CLAUDE", "MOUSE_ALERTS_"].iter().any(|p| variable.starts_with(p))
}

pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    for (variable, _) in std::env::vars_os().filter(|(v, _)| v.to_str().is_some_and(is_from_an_agent)) {
        command.env_remove(variable);
    }
    command
}

// ---- starting, following and ending one ----

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Start OMP in `folder`, or go on with `session` there. With an `opener` it speaks first. Returns the session.
async fn start(app: &AppHandle, folder: &str, session: Option<String>, opener: Option<&str>) -> Result<String, String> {
    if let Some(session) = &session {
        if has(app, session) {
            return Ok(session.clone());
        }
        if crate::dock::is_listed(app, session) {
            return Err("That chat is open in a terminal. Close it there first.".into());
        }
    }
    if !Path::new(folder).is_dir() {
        return Err(format!("The folder is gone: {folder}"));
    }
    let omp = program("omp").ok_or("OMP isn't installed on this PC.")?;
    if !crate::settings_window::has_omp_addon(app) {
        return Err("First connect OMP in the settings, under Agents.".into());
    }
    let key = session.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    launch(app, folder, &key, omp, opener).await
}

/// Start a chat that has its id already, as its brief is kept under it.
pub async fn start_new(app: &AppHandle, folder: &str, session: String, opener: Option<&str>) -> Result<String, String> {
    let _turn = ONE_AT_A_TIME.lock().await;
    start(app, folder, Some(session), opener).await
}

async fn launch(app: &AppHandle, folder: &str, key: &str, omp: PathBuf, opener: Option<&str>) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let host = tauri::async_runtime::spawn_blocking(host_program).await.map_err(|e| e.to_string())??;
    command(host).arg(FLAG).arg(key).arg(omp).arg(folder)
        .args(crate::roles::brief_of(key).map(|b| format!("--append-system-prompt={}", b.display())))
        .args(crate::pc::options(folder)?).envs(crate::pc::notes_for(folder)).envs(crate::crew::notes_for(app, key))
        .envs(opener.map(|o| ("MOUSE_ALERTS_OPENER", o))) // for our extension in OMP
        .current_dir(dirs::home_dir().unwrap_or_default()) // or it would keep `folder` from being moved
        .creation_flags(CREATE_NO_WINDOW)
        .spawn().map_err(|e| format!("Couldn't start it: {e}"))?;
    let omp = connect(app, key, CONNECT).await?;
    Ok(omp.session())
}

/// Get in touch with the host of `key`.
async fn connect(app: &AppHandle, key: &str, within: Duration) -> Result<Arc<Omp>, String> {
    let deadline = Instant::now() + within;
    let pipe = loop {
        match ClientOptions::new().open(format!("{PIPE}{key}")) {
            Ok(pipe) => break pipe,
            Err(e) if Instant::now() > deadline => return Err(format!("Couldn't start it: {e}")),
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
    let (from, mut pipe) = tokio::io::split(pipe);
    let mut said = crate::host::lines(from);
    let hello: Value = tokio::time::timeout(within, said.recv()).await.ok().flatten()
        .and_then(|line| serde_json::from_slice(&line).ok()).ok_or("Its host doesn't answer.")?;
    if hello["type"] != "host" {
        return Err(why(&hello));
    }
    let (to, mut mine) = mpsc::unbounded_channel::<String>();
    tauri::async_runtime::spawn(async move {
        use tokio::io::AsyncWriteExt;
        while let Some(line) = mine.recv().await {
            if pipe.write_all(format!("{line}\n").as_bytes()).await.is_err() || pipe.flush().await.is_err() {
                return;
            }
        }
    });
    let omp = Arc::new(Omp {
        key: key.into(), folder: hello["folder"].as_str().unwrap_or_default().into(), to, calls: Mutex::default(),
        live: Mutex::default(), asking: Mutex::default(), changed: Notify::new(),
    });
    let (ended, end) = oneshot::channel();
    tauri::async_runtime::spawn({
        let (app, omp) = (app.clone(), omp.clone());
        async move {
            let mut error = String::new();
            while let Some(line) = said.recv().await {
                let Ok(frame) = serde_json::from_slice::<Value>(&line) else { continue };
                if frame["type"] == "host_exit" {
                    error = why(&frame);
                    break;
                }
                take_in(&app, &omp, frame);
            }
            gone(&app, &omp);
            let _ = ended.send(error);
        }
    });
    tauri::async_runtime::spawn(show(app.clone(), Arc::downgrade(&omp)));
    let _ = omp.to.send(json!({ "type": "set_event_filter", "events": null, "messageUpdates": "delta" }).to_string());
    if let Err(e) = omp.look().await {
        let told = omp.live.lock().unwrap().notes.last().map(|n| n.text.clone());
        let error = tokio::time::timeout(Duration::from_secs(2), end).await.ok().and_then(Result::ok).filter(|e| !e.is_empty());
        let _ = omp.to.send(END.into());
        return Err(told.or(error).unwrap_or(e));
    }
    app.state::<Omps>().0.lock().unwrap().push(omp.clone());
    let project = crate::icons::root(Path::new(&omp.folder));
    let project = project.file_name().map_or_else(|| omp.folder.clone(), |n| n.to_string_lossy().into_owned());
    crate::dock::add(app, &omp.session(), &project, hello["pid"].as_u64().unwrap_or_default() as u32);
    if let Ok(all) = omp.call("get_available_commands", json!({}), ANSWER).await {
        omp.live.lock().unwrap().commands = all["commands"].as_array().cloned().unwrap_or_default();
    }
    Ok(omp)
}

fn why(exit: &Value) -> String {
    match exit["error"].as_str().unwrap_or_default() {
        "" => "OMP stopped right away.".into(),
        error => error.to_string(),
    }
}

fn gone(app: &AppHandle, omp: &Arc<Omp>) {
    app.state::<Omps>().0.lock().unwrap().retain(|o| !Arc::ptr_eq(o, omp));
    omp.calls.lock().unwrap().clear(); // ends the waits
    for (_, asked) in omp.asking.lock().unwrap().drain() {
        asked.abort();
    }
    crate::dock::status(app, AgentStatus {
        session_id: omp.session(), state: AgentState::Gone, at: 0, project: String::new(), title: String::new(), pid: 0,
    });
}

fn take_in(app: &AppHandle, omp: &Arc<Omp>, frame: Value) {
    match frame["type"].as_str().unwrap_or_default() {
        "response" => {
            let call = frame["id"].as_str().and_then(|id| omp.calls.lock().unwrap().remove(id));
            if let Some(call) = call {
                let _ = call.send(frame);
            }
        }
        "extension_ui_request" => asked(app, omp, frame),
        _ => {
            let is_stale = omp.live.lock().unwrap().event(&frame);
            omp.changed.notify_one();
            if is_stale {
                let omp = omp.clone();
                tauri::async_runtime::spawn(async move { omp.look().await });
            }
        }
    }
}

/// Pass on to the chat what is new, while it shows this session.
async fn show(app: AppHandle, omp: std::sync::Weak<Omp>) {
    loop {
        let Some(omp) = omp.upgrade() else { return };
        if tokio::time::timeout(Duration::from_secs(5), omp.changed.notified()).await.is_err() {
            continue;
        }
        let live = omp.live.lock().unwrap().clone();
        if crate::chat::is_showing(&app, &live.session) {
            let _ = app.emit_to("chat", "ma://live", live);
        }
        drop(omp);
        tokio::time::sleep(FRAME).await;
    }
}

/// Find the hosts that went on while this app was away.
pub async fn run(app: AppHandle) {
    let prefix = PIPE.rsplit('\\').next().unwrap();
    let names = std::fs::read_dir(r"\\.\pipe\").into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    let keys: Vec<String> = names.filter_map(|n| n.strip_prefix(prefix).map(str::to_string)).collect();
    for key in keys {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = connect(&app, &key, CONNECT).await {
                crate::boxlog::log(&format!("omp: lost {key}: {e}"));
            }
        });
    }
}

// ---- what OMP itself asks ----

/// The questions in a dialog of OMP: what to show for it.
fn questions(dialog: &Value) -> Option<QuestionSpec> {
    let text = |key: &str| plain(dialog[key].as_str().unwrap_or_default());
    let option = |label: &str, description: &str| QuestionOption { label: label.into(), description: plain(description) };
    let mut question = QuestionSpec { question: text("title"), ..Default::default() };
    match dialog["method"].as_str()? {
        "select" => {
            let labels = dialog["options"].as_array()?.iter().filter_map(Value::as_str).enumerate();
            question.options = labels.map(|(i, label)| option(label, dialog["optionDetails"][i]["description"].as_str().unwrap_or_default())).collect();
        }
        "confirm" => {
            question.question = [question.question, text("message")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
            question.options = vec![option("Yes", ""), option("No", "")];
        }
        "input" | "editor" => question.value = dialog["prefill"].as_str().unwrap_or_default().into(),
        _ => return None,
    }
    if question.question.is_empty() {
        question.question = "OMP asks".into();
    }
    Some(question)
}

/// What to tell OMP when the user answers `dialog` with `answer`, and what to say to the agent besides.
fn reply_to(dialog: &Value, answer: &str) -> (Value, Option<String>) {
    let mut reply = json!({ "type": "extension_ui_response", "id": dialog["id"] });
    let is_offered = dialog["options"].as_array().is_some_and(|all| all.iter().any(|o| o == answer));
    match dialog["method"].as_str().unwrap_or_default() {
        "confirm" if answer == "Yes" || answer == "No" => reply["confirmed"] = json!(answer == "Yes"),
        "select" | "confirm" if !is_offered => {
            reply["cancelled"] = json!(true);
            return (reply, Some(answer.into())); // something else, in the user's own words
        }
        _ => reply["value"] = json!(answer),
    }
    (reply, None)
}

fn asked(app: &AppHandle, omp: &Arc<Omp>, dialog: Value) {
    let id = dialog["id"].as_str().unwrap_or_default().to_string();
    match dialog["method"].as_str().unwrap_or_default() {
        "cancel" => {
            if let Some(asked) = dialog["targetId"].as_str().and_then(|id| omp.asking.lock().unwrap().remove(id)) {
                asked.abort();
            }
        }
        "notify" => {
            let message = dialog["message"].as_str().unwrap_or_default();
            if !message.ends_with("answered by extension") { // that was the user, through us
                omp.live.lock().unwrap().note(message, dialog["notifyType"] == "error");
                omp.changed.notify_one();
            }
        }
        "open_url" => {
            if let Some(url) = dialog["launchUrl"].as_str().or(dialog["url"].as_str()) {
                crate::presenter::open_link(url.into());
            }
        }
        _ => {
            let Some(question) = questions(&dialog) else { return };
            let (app, asker) = (app.clone(), omp.clone());
            let key = id.clone();
            let task = tauri::async_runtime::spawn(async move {
                let session = asker.session();
                // Our extension brings approvals too, with more about them. A plan is only asked here.
                if dialog["approval"] == true && dialog["planFilePath"].is_null() {
                    tokio::time::sleep(LISTED).await;
                    if crate::dock::asks_approval(&app, &session) {
                        return;
                    }
                }
                let project = crate::icons::root(Path::new(&asker.folder));
                let request = Request {
                    kind: RequestKind::Question, session_id: session, summary: "OMP has a question for you".into(),
                    project: project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    project_dir: project.to_string_lossy().into_owned(), questions: vec![question], patient: true,
                    ..Default::default()
                };
                let cfg = app.state::<AppState>().config.lock().unwrap().clone();
                let presenter = crate::presenter::TauriPresenter { app: app.clone() };
                let answer = loop {
                    let response = server::handle_request(request.clone(), &cfg, None, &presenter).await;
                    match (response.decision, response.answers.into_iter().next()) {
                        (Decision::Allow, Some(answer)) => break answer,
                        _ => tokio::time::sleep(Duration::from_secs(30)).await,
                    }
                };
                asker.asking.lock().unwrap().remove(&id);
                let (reply, words) = reply_to(&dialog, &answer);
                let _ = asker.to.send(reply.to_string());
                if let Some(words) = words {
                    let _ = asker.call("prompt", json!({ "message": words, "streamingBehavior": "steer" }), ANSWER).await;
                }
            });
            omp.asking.lock().unwrap().insert(key, task);
        }
    }
}

// ---- for the pages ----

/// Send `text` to `session` if it runs here; else `None`. An error means it was NOT sent.
pub async fn write(app: &AppHandle, session: &str, text: &str, pictures: &[String]) -> Option<Result<(), String>> {
    let omp = find(app, session)?;
    Some(send(&omp, text, pictures).await)
}

async fn send(omp: &Omp, text: &str, pictures: &[String]) -> Result<(), String> {
    let mut images = Vec::new();
    for path in pictures {
        let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
        let kind = match Path::new(path).extension().and_then(|e| e.to_str()) {
            Some("jpg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            _ => "image/png",
        };
        images.push(json!({ "type": "image", "mimeType": kind, "data": base64::engine::general_purpose::STANDARD.encode(bytes) }));
    }
    omp.call("prompt", json!({ "message": text, "images": images, "streamingBehavior": "steer" }), ANSWER).await?;
    // OMP only thinks of titles in a terminal.
    if omp.live.lock().unwrap().name.is_empty() && !text.starts_with('/') && !text.starts_with(crate::room::HEAD) {
        let name = title(text);
        if !name.is_empty() && omp.call("set_session_name", json!({ "name": name }), ANSWER).await.is_ok() {
            omp.live.lock().unwrap().name = name;
        }
    }
    Ok(())
}

/// The start of the first line of `text`, to call the chat by.
fn title(text: &str) -> String {
    const CHARS: usize = 48;
    let line = text.trim().lines().next().unwrap_or_default().trim();
    if line.chars().count() <= CHARS {
        return line.to_string();
    }
    let start: String = line.chars().take(CHARS).collect();
    format!("{}…", start.rsplit_once(' ').map_or(start.as_str(), |(words, _)| words))
}

#[tauri::command]
pub fn omp_live(app: AppHandle, session: String) -> Option<Value> {
    find(&app, &session).map(|o| json!(*o.live.lock().unwrap()))
}

/// Something the chat's own buttons do.
#[tauri::command]
pub async fn omp_do(app: AppHandle, session: String, what: String, with: Value) -> Result<Value, String> {
    const MAY: [&str; 4] = ["abort_and_restore_queue", "get_model_picker", "set_model", "set_thinking_level"];
    if !MAY.contains(&what.as_str()) || !with.is_object() {
        return Err("Not something this can do.".into());
    }
    let omp = find(&app, &session).ok_or("That agent has stopped.")?;
    let answer = omp.call(&what, with, ANSWER).await;
    if what.starts_with("set_") {
        let _ = omp.look().await;
    }
    answer
}

/// Start an agent in `folder`, or go on with `session` there. Returns its session.
#[tauri::command]
pub async fn omp_start(app: AppHandle, folder: String, session: Option<String>) -> Result<String, String> {
    let is_pc = crate::pc::is_its(&folder);
    if is_pc && session.is_none() {
        return crate::pc::fresh(&app).await;
    }
    let started = {
        let _turn = ONE_AT_A_TIME.lock().await;
        start(&app, &folder, session, None).await?
    };
    if is_pc {
        crate::pc::is_now(&app, &started);
    } else {
        crate::crew::is_now(&app, &started);
    }
    Ok(started)
}

/// End `session` if it runs here.
pub async fn end(app: &AppHandle, session: &str) -> Result<(), String> {
    let Some(omp) = find(app, session) else { return Ok(()) };
    let _ = omp.to.send(END.into());
    let deadline = Instant::now() + LEAVE;
    while has(app, session) {
        if Instant::now() > deadline {
            return Err("It doesn't want to stop.".into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// Go on with `session` in a terminal.
#[tauri::command]
pub async fn open_in_terminal(app: AppHandle, session: String, folder: String, agent: String) -> Result<(), String> {
    if !session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || !Path::new(&folder).is_dir() {
        return Err("Its folder is gone.".into());
    }
    if crate::pc::is_its(&folder) {
        return Err("This one only runs here.".into());
    }
    if has(&app, &session) {
        end(&app, &session).await?;
    } else if crate::dock::is_listed(&app, &session) {
        return crate::dock::dock_terminal(app, session);
    }
    let run = if agent == "claude" {
        vec!["cmd.exe".to_string(), "/k".into(), "claude".into(), "--resume".into(), session]
    } else {
        let omp = program("omp").ok_or("OMP isn't installed on this PC.")?;
        let brief = crate::roles::brief_of(&session).map(|b| format!("--append-system-prompt={}", b.display()));
        [omp.to_string_lossy().into_owned(), "--resume".into(), session].into_iter().chain(brief).collect()
    };
    in_terminal(&folder, &run)
}

/// Open a terminal in `folder` that runs `run`.
pub fn in_terminal(folder: &str, run: &[String]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    command("wt.exe").arg("-d").arg(folder).args(run).spawn()
        .or_else(|_| command(&run[0]).args(&run[1..]).current_dir(folder).creation_flags(CREATE_NEW_CONSOLE).spawn())
        .map(|_| ()).map_err(|e| e.to_string())
}

/// The chats of before, newest first: `Past` in `home.ts`.
#[tauri::command]
pub async fn past_chats(app: AppHandle) -> Result<Vec<Value>, String> {
    const MOST: usize = 1500;
    let look = move || {
        let homes = crate::chat::homes().ok_or("no home folder")?;
        let mut there: HashMap<String, bool> = HashMap::new();
        Ok(homes.past(MOST).into_iter().map(|past| {
            let exists = *there.entry(past.cwd.clone()).or_insert_with(|| Path::new(&past.cwd).is_dir());
            let is_open = crate::dock::is_listed(&app, &past.session);
            let name = crate::looks::name_of(&app, &past.session);
            let mut past = json!(past);
            if let Some(name) = name {
                past["title"] = json!(name);
            }
            past["exists"] = json!(exists);
            past["open"] = json!(is_open);
            past["home"] = if crate::pc::is_its(past["cwd"].as_str().unwrap_or_default()) { json!(crate::pc::RESTING) }
                else { json!(crate::crew::of(&app, past["session"].as_str().unwrap_or_default()).map(|m| format!("crew:{}", m.id))) };
            past
        }).collect())
    };
    tauri::async_runtime::spawn_blocking(look).await.map_err(|e| e.to_string())?
}

/// Let the user pick a folder.
#[tauri::command]
pub async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    let picked = rfd::AsyncFileDialog::new().set_title("Choose the folder of a project").set_parent(&window).pick_folder().await;
    picked.map(|f| f.path().to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_message_as_it_is_written() {
        let mut live = Live::default();
        let update = |kind: &str, delta: &str| json!({ "type": "message_update", "message": { "role": "assistant" }, "assistantMessageEvent": { "type": kind, "delta": delta } });
        live.event(&update("text_delta", "the end of one we came in on"));
        assert_eq!(live.text, "");
        live.event(&json!({ "type": "message_start", "message": { "role": "assistant" } }));
        for (kind, delta) in [("thinking_delta", "hm"), ("text_start", ""), ("text_delta", "One"), ("text_start", ""), ("text_delta", "Two")] {
            live.event(&update(kind, delta));
        }
        assert_eq!((live.text.as_str(), live.thought.as_str(), live.done), ("One\n\nTwo", "hm", false));
        live.event(&json!({ "type": "message_end", "message": { "role": "toolResult" } }));
        assert!(!live.done);
        live.event(&json!({ "type": "message_end", "message": { "role": "assistant" } }));
        assert!(live.done && live.text == "One\n\nTwo");
        assert!(live.event(&json!({ "type": "agent_end", "isTerminal": true })) && !live.working);
    }

    #[test]
    fn answers_what_omp_itself_asks() {
        let plan = json!({ "id": "1", "method": "select", "title": "\u{1b}[1mPlan\u{1b}[0m ready", "options": ["Approve and execute", "Refine plan"], "optionDetails": [{}, { "description": "Go on" }] });
        let q = questions(&plan).unwrap();
        assert_eq!((q.question.as_str(), q.options.len(), q.options[1].description.as_str()), ("Plan ready", 2, "Go on"));
        assert_eq!(reply_to(&plan, "Refine plan"), (json!({ "type": "extension_ui_response", "id": "1", "value": "Refine plan" }), None));
        assert_eq!(reply_to(&plan, "Use fewer files"), (json!({ "type": "extension_ui_response", "id": "1", "cancelled": true }), Some("Use fewer files".into())));
        let sure = json!({ "id": "2", "method": "confirm", "title": "Sure?", "message": "It deletes it." });
        assert_eq!(questions(&sure).unwrap().question, "Sure?\nIt deletes it.");
        assert_eq!(reply_to(&sure, "No").0["confirmed"], false);
        assert_eq!(reply_to(&json!({ "id": "3", "method": "input" }), "x").0["value"], "x");
        assert!(questions(&json!({ "method": "form" })).is_none()); // our extension brings those
    }

    #[test]
    fn calls_a_chat_by_how_it_starts() {
        assert_eq!(title("Fix the build\nplease"), "Fix the build");
        assert_eq!(title(&"word ".repeat(30)), format!("{}…", ["word"; 9].join(" ")));
        assert!(is_from_an_agent("PI_NO_PTY") && !is_from_an_agent("PI_CODING_AGENT_DIR") && !is_from_an_agent("PATH"));
    }
}
