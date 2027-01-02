//! "My PC": the agent that belongs to no project. Its bubble is always in the dock, whether it runs or not.
//! It is an OMP without a terminal, in a folder of its own.
//!
//! It may look at the whole PC, so it asks before it does anything else ([`options`]). That goes with its
//! folder, not with how it was started: going on with an old chat must not lift it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::settings_window::AppState;

/// Its session for the pages, while it doesn't run.
pub const RESTING: &str = "pc";
/// Its bubble and the project of its chats are called after the folder.
const NAME: &str = "My PC";
/// Left alone for this long, it ends.
const REST: Duration = Duration::from_secs(60 * 60);
const TICK: Duration = Duration::from_secs(60);
const NOTES_CHARS: usize = 8000;
const TOOLS: &str = "read,grep,glob,find,web_search,ask,todo,wait,bash,edit,write,tell_agent,keep_notes,open_chat,start_project,suggest_agent";
/// Over whatever the user's own OMP settings allow.
const CONFIG: &str = "# Written by Mouse Alerts: the agent for this PC asks before it does anything but look.
tools:
   approvalMode: always-ask
   approval:
      bash: prompt
      edit: prompt
      write: prompt
      tell_agent: prompt
";

/// The session it has, or had last.
#[derive(Default)]
pub struct Pc(Mutex<Option<String>>);

fn settings() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts"))
}

pub fn dir() -> Option<PathBuf> {
    Some(settings()?.join(NAME))
}

pub fn is_its(folder: &str) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    dir().is_some_and(|dir| {
        let (dir, folder) = (plain(&dir), plain(Path::new(folder)));
        folder == dir || folder.starts_with(&format!("{dir}\\"))
    })
}

/// How OMP has to be started in `folder`: nothing special for any but its own.
pub fn options(folder: &str) -> Result<Vec<String>, String> {
    if !is_its(folder) {
        return Ok(Vec::new());
    }
    let config = settings().ok_or("no settings folder")?.join("my-pc.yml");
    std::fs::write(&config, CONFIG).map_err(|e| e.to_string())?;
    Ok(vec![
        format!("--config={}", config.display()), "--approval-mode=always-ask".into(), format!("--tools={TOOLS}"), "--only-mcp=none".into(),
    ])
}

/// Where its notes are, for our extension in OMP, which then gives it its own tools.
pub fn notes_for(folder: &str) -> Option<(&'static str, PathBuf)> {
    is_its(folder).then(|| dir().map(|d| ("MOUSE_ALERTS_PC", d.join("notes.md")))).flatten()
}

fn is_on(app: &AppHandle) -> bool {
    app.state::<AppState>().config.lock().unwrap().pc_agent && crate::settings_window::has_omp_addon(app)
}

/// Its chat, while it runs.
pub fn current(app: &AppHandle) -> Option<String> {
    app.state::<Pc>().0.lock().unwrap().clone()
}

/// `agents` as the dock has them, with this one first.
pub fn put_first(app: &AppHandle, agents: &mut Vec<Value>) {
    let session = current(app);
    let at = agents.iter().position(|a| session.as_deref().is_some_and(|s| a["session"] == s));
    if let Some(at) = at {
        let mut this = agents.remove(at);
        this["pc"] = json!(true);
        agents.insert(0, this);
    } else if is_on(app) {
        agents.insert(0, json!({
            "session": RESTING, "project": NAME, "title": "", "doing": "done", "since": 0, "seen": true, "unread": 0,
            "background": true, "pc": true, "resting": true,
        }));
    }
}

fn session_file() -> Option<PathBuf> {
    Some(settings()?.join("my-pc-session.txt"))
}

/// This is its chat from now on.
pub fn is_now(app: &AppHandle, session: &str) {
    let before = app.state::<Pc>().0.lock().unwrap().replace(session.into());
    if let Some(file) = session_file() {
        let _ = std::fs::write(file, session);
    }
    if let Some(before) = before.filter(|b| b != session && crate::dock::rests(app, b).is_some()) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { crate::omp::end(&app, &before).await });
    }
    crate::dock::changed(app);
}

/// What it is told: who it is, and its notes so far.
fn brief(folder: &Path) -> String {
    let home = dirs::home_dir().unwrap_or_default();
    let plain = |path: PathBuf| path.to_string_lossy().replace('\\', "/");
    let notes = folder.join("notes.md");
    let claude = crate::chat::homes().map(|h| h.claude).unwrap_or_default();
    let known: String = std::fs::read_to_string(&notes).unwrap_or_default().trim().chars().take(NOTES_CHARS).collect();
    include_str!("../roles/pc.md")
        .replace("{agents}", &plain(folder.with_file_name("agents.json"))).replace("{claude}", &plain(claude))
        .replace("{home}", &plain(home)).replace("{notes}", &plain(notes))
        .replace("{guide}", &crate::drawer::drawer_guide().map(plain).unwrap_or_default())
        + "\n### What they say now\n" + if known.is_empty() { "Nothing yet." } else { &known } + "\n"
}

/// Its folder, with the picture for its bubble.
fn make_folder() -> Result<PathBuf, String> {
    let folder = dir().ok_or("no settings folder")?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let icon = folder.join("icon.svg");
    if !icon.exists() {
        std::fs::write(icon, include_str!("../roles/pc.svg")).map_err(|e| e.to_string())?;
    }
    Ok(folder)
}

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn model_file() -> Result<PathBuf, String> {
    Ok(settings().ok_or("no settings folder")?.join("my-pc-model.txt"))
}

fn read_model(file: &Path) -> Result<String, String> {
    match std::fs::read_to_string(file) {
        Ok(model) => Ok(model),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("Couldn't read My PC's model: {e}")),
    }
}

#[tauri::command]
pub fn pc_model() -> Result<String, String> {
    read_model(&model_file()?)
}

/// My PC always runs in OMP so its approval and tool restrictions stay in effect.
pub(crate) fn runs() -> Result<protocol::Runs, String> {
    Ok(protocol::Runs { model: pc_model()?, ..protocol::Runs::of("omp") })
}

/// Use the choice in this chat if it's running, and remember it for the next one.
#[tauri::command]
pub async fn pc_set_model(app: AppHandle, session: Option<String>, model: String) -> Result<(), String> {
    let _turn = ONE_AT_A_TIME.lock().await;
    let file = model_file()?;
    if let Some(session) = session {
        if !crate::omp::folder(&app, &session).is_some_and(|folder| is_its(&folder)) {
            return Err("That My PC chat isn't running.".into());
        }
        let (provider, id) = model.split_once('/').ok_or("Choose a model from the list.")?;
        crate::omp::omp_do(app, session, "set_model".into(), json!({ "provider": provider, "modelId": id })).await?;
    }
    std::fs::create_dir_all(file.parent().unwrap()).and_then(|()| crate::store::replace(&file, model))
        .map_err(|e| format!("Couldn't remember My PC's model: {e}"))
}

/// Start it with an empty chat.
pub async fn fresh(app: &AppHandle) -> Result<String, String> {
    let _turn = ONE_AT_A_TIME.lock().await;
    start(app).await
}

async fn start(app: &AppHandle) -> Result<String, String> {
    let runs = runs()?;
    let folder = make_folder()?;
    let session = uuid::Uuid::new_v4().to_string();
    crate::roles::write_brief(&session, &brief(&folder))?;
    let session = crate::omp::start_new(app, &folder.to_string_lossy(), session, None, &runs).await?;
    is_now(app, &session);
    Ok(session)
}

/// Start a new chat with it. Returns its session.
#[tauri::command]
pub async fn pc_start(app: AppHandle) -> Result<String, String> {
    fresh(&app).await
}

/// The chat that runs, or a new one. A chat that has ended stays ended until the user goes on with it.
pub async fn running(app: &AppHandle) -> Result<String, String> {
    let _turn = ONE_AT_A_TIME.lock().await;
    match current(app).filter(|last| crate::omp::has(app, last)) {
        Some(last) => {
            crate::dock::hide(app, &last, false);
            Ok(last)
        }
        None => start(app).await,
    }
}

/// Take its bubble away. The settings bring it back.
pub fn put_away(app: &AppHandle, session: &str) -> bool {
    if session != RESTING && current(app).as_deref() != Some(session) {
        return false;
    }
    {
        let state = app.state::<AppState>();
        let mut cfg = state.config.lock().unwrap();
        cfg.pc_agent = false;
        crate::settings_window::persist(&cfg);
    }
    crate::dock::changed(app);
    session == RESTING
}

/// Open its notes, to read or change.
#[tauri::command]
pub fn pc_notes() -> Result<(), String> {
    let folder = dir().ok_or("no settings folder")?;
    let notes = folder.join("notes.md");
    if !notes.exists() {
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&notes, "")).map_err(|e| e.to_string())?;
    }
    open::that_detached(notes).map_err(|e| e.to_string())
}

/// It doesn't stay in memory while the user has no use for it.
pub async fn run(app: AppHandle) {
    let _ = make_folder();
    let last = session_file().and_then(|f| std::fs::read_to_string(f).ok()).filter(|s| !s.is_empty());
    *app.state::<Pc>().0.lock().unwrap() = last;
    crate::dock::changed(&app);
    loop {
        tokio::time::sleep(TICK).await;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let current = current(&app);
        for session in crate::dock::listed(&app) {
            if !crate::omp::folder(&app, &session).is_some_and(|f| is_its(&f)) || crate::chat::is_showing(&app, &session) {
                continue;
            }
            // One the user left for a new chat only had to finish, and to be read.
            let rest = if current.as_ref() == Some(&session) { REST } else { Duration::ZERO };
            if !crate::warm::is_kept(&app, &session) && crate::dock::rests(&app, &session).is_some_and(|since| now.saturating_sub(Duration::from_millis(since)) > rest) {
                let _ = crate::omp::end(&app, &session).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_folder_always_has_the_limits_and_no_other_does() {
        let dir = dir().unwrap().to_string_lossy().into_owned();
        for its in [dir.clone(), dir.to_uppercase(), dir.replace('\\', "/"), format!("{dir}\\"), format!("{dir}\\sub")] {
            assert!(is_its(&its), "{its}");
        }
        for other in [format!("{dir} 2"), "C:\\x".into(), String::new()] {
            assert!(!is_its(&other) && options(&other).unwrap().is_empty() && notes_for(&other).is_none(), "{other}");
        }
    }

    #[test]
    fn its_model_is_independent_of_omp_defaults_and_can_be_cleared() {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("my-pc-model.txt");
        assert_eq!(read_model(&file).unwrap(), "");
        crate::store::replace(&file, "openai-codex/gpt-6-sol").unwrap();
        assert_eq!(read_model(&file).unwrap(), "openai-codex/gpt-6-sol");
        crate::store::replace(&file, "").unwrap();
        assert_eq!(read_model(&file).unwrap(), "");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn its_brief_has_no_gaps() {
        let brief = brief(&dir().unwrap());
        assert!(!brief.contains('{') && brief.contains("agents.json"));
    }
}
