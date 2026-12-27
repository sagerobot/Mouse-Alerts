//! What an agent can begin as: with a brief that comes before the chat, one of ours or one the user made in an older
//! version. `projects.ts` offers them as a start for a lasting agent.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::AppHandle;

/// What one with a brief hears first, so that it is the one to say hello. No quotes in it: a terminal gets it too.
pub const OPENER: &str = "The user just started you with the instructions you were given, and has not said anything yet. \
    Speak first. Take one quick look at the project, with a few read-only steps at most, like its README, git status and the last commits. \
    Then greet the user in two or three short sentences: who you are here, what you can do for them, and what you noticed. \
    End with asking what they want, and offer two or three short things to begin with that fit this project. \
    Do not start on any of them and change nothing until they answer.";

/// The same for one without a brief: an agent gets its bubble with its first turn, so an empty chat would be nowhere to be found.
fn greeter(folder: &str) -> String {
    let name = Path::new(folder).file_name().unwrap_or_default().to_string_lossy();
    format!("The user just opened this chat in the project {name} and has not said anything yet. \
        Say hello in one short sentence that names the project, and ask what they want to do. \
        Use no tools, read nothing, and start on nothing until they answer.")
}

/// `Role` in `projects.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Role {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// An emoji.
    pub icon: String,
    /// In a few words, for its card.
    #[serde(default)]
    pub about: String,
    pub brief: String,
    /// The one program it is for; empty: all of them.
    #[serde(default)]
    pub only: String,
}

fn ours() -> Vec<Role> {
    let role = |id: &str, name: &str, icon: &str, about: &str, brief: &str| Role {
        id: id.into(), name: name.into(), icon: icon.into(), about: about.into(), brief: brief.into(), only: String::new(),
    };
    vec![
        role("lead", "Lead", "🧭", "Gets everything you ask for, hands it to the right agent and checks the work", LEAD),
        role("planner", "Planner", "🗺️", "Works out what to build with you, before anything is built", include_str!("../roles/planner.md")),
        role("fixer", "Bug fixer", "🔧", "Finds out why something is broken, and fixes that", include_str!("../roles/fixer.md")),
        role("reviewer", "Reviewer", "🔍", "Looks for mistakes in finished work", include_str!("../roles/reviewer.md")),
    ]
}

fn dir() -> Result<PathBuf, String> {
    Ok(dirs::config_dir().ok_or("no settings folder")?.join("mouse-alerts"))
}

/// The user's own.
fn own(file: &Path) -> Result<Vec<Role>, String> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{} can't be read: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

/// The instructions of the role `id`.
pub fn brief_for(id: &str) -> Option<String> {
    ours().into_iter().chain(own_file().and_then(|f| own(&f)).unwrap_or_default()).find(|r| r.id == id).map(|r| r.brief)
}

pub const LEAD: &str = include_str!("../roles/lead.md");

/// The same as a file, for one that begins to lead in the middle of a chat.
pub fn lead_guide() -> Result<PathBuf, String> {
    let file = dir()?.join("lead.md");
    crate::store::replace(&file, LEAD).map_err(|e| e.to_string())?;
    Ok(file)
}

fn own_file() -> Result<PathBuf, String> {
    Ok(dir()?.join("my-agents.json"))
}

/// The brief `session` was started with, if any. Going on with the chat later needs it again.
pub fn brief_of(session: &str) -> Option<PathBuf> {
    dir().ok().map(|d| d.join("briefs").join(format!("{session}.md"))).filter(|f| f.is_file())
}

/// The id and name of the role that `session` was started with, if any.
pub fn role_of(session: &str) -> Option<(String, String)> {
    serde_json::from_slice(&std::fs::read(brief_of(session)?.with_extension("role")).ok()?).ok()
}

pub fn write_brief(session: &str, brief: &str) -> Result<PathBuf, String> {
    let dir = dir()?.join("briefs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{session}.md"));
    std::fs::write(&file, brief).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Whether a terminal would find `name`; npm installs programs as `.cmd`.
fn is_installed(name: &str) -> bool {
    crate::omp::program(name).is_some()
        || std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|dir| dir.join(format!("{name}.cmd")).is_file())
}

/// What there is to choose from: `Choices` in `projects.ts`.
#[tauri::command]
pub async fn start_choices(app: AppHandle) -> Value {
    let (own, error) = match own_file().and_then(|f| own(&f)) {
        Ok(own) => (own, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let omp = if !is_installed("omp") { "missing" } else if crate::settings_window::has_omp_addon(&app) { "ready" } else { "setup" };
    let there = |name| if is_installed(name) { "ready" } else { "missing" };
    json!({
        "programs": { "omp": omp, "antigravity": there("agy"), "claude": there("claude"), "codex": there("codex"), "opencode": there("opencode") },
        "ours": ours(), "own": own, "error": error,
    })
}

/// Start `program` in `folder` as `role` (empty: as it is). Returns its session.
#[tauri::command]
pub async fn start_agent(app: AppHandle, folder: String, program: String, role: String) -> Result<String, String> {
    start_on(app, folder, protocol::Runs::of(program), role, "").await
}

/// The same for a project that has no folder yet.
pub async fn start_project(app: AppHandle, folder: String, runs: protocol::Runs, role: String, task: &str) -> Result<String, String> {
    make_folder(Path::new(&folder))?;
    // So that it can go back to how things were. Without git it does without.
    let mut git = tokio::process::Command::new("git");
    let _ = git.arg("init").current_dir(&folder).creation_flags(crate::omp::CREATE_NO_WINDOW).output().await;
    crate::crew::project_keep(app.clone(), folder.clone(), true)?;
    start_on(app, folder, runs, role, task).await
}

/// Make the folder of a new project, never on top of something.
fn make_folder(folder: &Path) -> Result<(), String> {
    if !folder.is_absolute() {
        return Err(format!("{} isn't a full path.", folder.display()));
    }
    // One that failed halfway only has that in it.
    if folder.is_file() || std::fs::read_dir(folder).is_ok_and(|all| all.flatten().any(|e| e.file_name() != ".git")) {
        return Err(format!("{} exists already.", folder.display()));
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("Couldn't make {}: {e}", folder.display()))
}

/// Start what `runs` says in `folder` as `role`, with `task` as the first message. Without one it says hello.
pub async fn start_on(app: AppHandle, folder: String, runs: protocol::Runs, role: String, task: &str) -> Result<String, String> {
    let role = if role.is_empty() { None } else {
        let own = own(&own_file()?)?;
        Some(ours().into_iter().chain(own).find(|r| r.id == role).ok_or("That agent is gone.")?)
    };
    let session = uuid::Uuid::new_v4().to_string();
    let file = role.as_ref().map(|r| write_brief(&session, &r.brief)).transpose()?;
    if let Some((file, r)) = file.as_ref().zip(role) {
        std::fs::write(file.with_extension("role"), json!([r.id, r.name]).to_string()).map_err(|e| e.to_string())?; // for what other agents call it
    }
    let opener = if file.is_some() { OPENER.to_string() } else { greeter(&folder) };
    if runs.program != "omp" && crate::kinds::kind(&runs.program).is_none() {
        return Err("Not a program this can start.".into());
    }
    let session = crate::omp::start_new(&app, &folder, session, task.is_empty().then_some(opener.as_str()), &runs).await?;
    if !task.is_empty() {
        crate::chat::chat_write(app, session.clone(), task.into(), Vec::new()).await
            .map_err(|e| format!("Its chat is open, but it didn't get the task: {e}"))?;
    }
    Ok(session)
}

#[cfg(test)]
mod start_tests {
    use super::make_folder;

    #[test]
    fn a_new_project_never_lands_on_top_of_something() {
        let dir = std::env::temp_dir().join(format!("ma-start-{}", uuid::Uuid::new_v4()));
        let new = dir.join("Recipe Box");
        make_folder(&new).unwrap();
        // One that failed halfway can be tried again.
        std::fs::create_dir(new.join(".git")).unwrap();
        make_folder(&new).unwrap();
        std::fs::write(new.join("a.txt"), "mine").unwrap();
        assert!(make_folder(&new).unwrap_err().contains("exists already"));
        assert!(make_folder(&new.join("a.txt")).unwrap_err().contains("exists already"));
        assert!(make_folder(std::path::Path::new("Recipe Box")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
