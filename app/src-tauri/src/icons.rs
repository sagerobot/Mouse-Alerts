//! The picture on an agent's bubble: what the user chose for its project, else the project's own icon.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::settings_window::AppState;

/// How deep to look for one, and how many files at most.
const DEEP: usize = 4;
const MOST_FILES: usize = 4000;
const MOST_BYTES: u64 = 1024 * 1024;
const NAMES: [&str; 5] = ["icon", "app-icon", "favicon", "logo", "icon-small"];
const KINDS: [(&str, &str); 4] = [("svg", "image/svg+xml"), ("png", "image/png"), ("ico", "image/x-icon"), ("webp", "image/webp")];
/// Where other people's icons are.
const SKIP: [&str; 9] = ["node_modules", "target", "dist", "build", "vendor", "venv", "test", "tests", "docs"];

/// What was found for each project, and the one an agent put in place for it, with when.
#[derive(Default)]
pub struct Icons(Mutex<HashMap<PathBuf, Option<PathBuf>>>, Mutex<HashMap<PathBuf, Placed>>);

type Placed = Option<(PathBuf, std::time::SystemTime)>;

/// The icon in `.mouse-alerts` of `project`: the place that `drawer-guide.md` gives agents for it.
fn placed(project: &Path) -> Placed {
    KINDS.iter().map(|(kind, _)| project.join(".mouse-alerts").join(format!("icon.{kind}"))).find_map(|file| {
        let about = file.metadata().ok().filter(|m| m.is_file() && (1..=MOST_BYTES).contains(&m.len()))?;
        Some((file, about.modified().ok()?))
    })
}

/// Show it when an agent puts an icon in place for the project of one of `sessions`, or takes it away.
pub async fn watch(app: &AppHandle, sessions: &[String]) {
    let mut is_new = false;
    for session in sessions {
        let Some(project) = project_of(app, session).await else { continue };
        let now = placed(&project);
        let before = app.state::<Icons>().1.lock().unwrap().insert(project, now.clone());
        is_new |= before.is_some_and(|b| b != now);
    }
    if is_new {
        let _ = app.emit("ma://icon", ());
    }
}

/// The project that `folder` is in: the nearest one upward with a `.git`, else itself.
pub fn root(folder: &Path) -> PathBuf {
    folder.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(folder).to_path_buf()
}

/// The project to list `folder` under: the outermost one it is in, so that a worktree or a repository inside
/// another counts as that one. A `.git` in the home folder or above it is no project. `None` for a temporary folder.
pub fn listed_as(folder: &Path) -> Option<PathBuf> {
    let is_temporary = || Some(folder.canonicalize().ok()?.starts_with(std::env::temp_dir().canonicalize().ok()?));
    if is_temporary() == Some(true) {
        return None;
    }
    Some(outermost(folder, &dirs::home_dir().unwrap_or_default()))
}

fn outermost(folder: &Path, home: &Path) -> PathBuf {
    folder.ancestors().filter(|dir| !home.starts_with(dir) && dir.join(".git").exists()).last().unwrap_or(folder).to_path_buf()
}

/// The project's own icon: the one nearest its root.
fn own(project: &Path) -> Option<PathBuf> {
    let mut level = vec![project.to_path_buf()];
    let mut seen = 0;
    for _ in 0..DEEP {
        let mut best: Option<((usize, usize), PathBuf)> = None;
        let mut next = Vec::new();
        for entry in level.iter().filter_map(|dir| std::fs::read_dir(dir).ok()).flatten().flatten() {
            seen += 1;
            if seen > MOST_FILES {
                return best.map(|b| b.1);
            }
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().to_lowercase());
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                // One with a `.git` is another project, in a folder of projects.
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) && !path.join(".git").exists() {
                    next.push(path);
                }
                continue;
            }
            let Some((stem, extension)) = name.rsplit_once('.') else { continue };
            let rank = NAMES.iter().position(|n| *n == stem).zip(KINDS.iter().position(|(k, _)| *k == extension));
            let Some(rank) = rank.filter(|r| best.as_ref().is_none_or(|b| *r < b.0)) else { continue };
            if entry.metadata().is_ok_and(|m| (1..=MOST_BYTES).contains(&m.len())) {
                best = Some((rank, path));
            }
        }
        if let Some((_, path)) = best {
            return Some(path);
        }
        level = next;
    }
    None
}

fn as_url(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    let kind = if extension == "jpg" { "image/jpeg" } else { KINDS.iter().find(|(k, _)| *k == extension)?.1 };
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Where `session` works.
pub async fn folder_of(app: &AppHandle, session: &str) -> Option<String> {
    if session == crate::pc::RESTING {
        return crate::pc::dir().map(|d| d.to_string_lossy().into_owned());
    }
    if let Some(folder) = crate::crew::folder_in(session) {
        return Some(folder.into());
    }
    if let Some(m) = crate::crew::of(app, session) {
        return Some(m.folder);
    }
    crate::chat::read(app, session.into(), |t, _| t.cwd().to_string()).await.ok()
        .filter(|f| !f.is_empty()).or_else(|| crate::omp::folder(app, session))
}

async fn project_of(app: &AppHandle, session: &str) -> Option<PathBuf> {
    Some(root(Path::new(&folder_of(app, session).await?)))
}

/// What goes on the bubble of `session`: `{ emoji }`, `{ url }`, or neither. `chosen`: the user picked it.
#[tauri::command]
pub async fn agent_icon(app: AppHandle, session: String) -> Value {
    match project_of(&app, &session).await {
        Some(project) => icon_of(app, project, true).await,
        None => Value::Null,
    }
}

/// What it would be if the user hadn't chosen one.
#[tauri::command]
pub async fn own_icon(app: AppHandle, session: String) -> Value {
    match project_of(&app, &session).await {
        Some(project) => icon_of(app, project, false).await,
        None => Value::Null,
    }
}

/// The same for the project that `folder` is in.
#[tauri::command]
pub async fn folder_icon(app: AppHandle, folder: String) -> Value {
    icon_of(app, root(Path::new(&folder)), true).await
}

async fn icon_of(app: AppHandle, project: PathBuf, or_chosen: bool) -> Value {
    let chosen = app.state::<AppState>().config.lock().unwrap().icons.get(&*project.to_string_lossy()).cloned().filter(|_| or_chosen);
    let look = move || {
        if let Some(icon) = chosen {
            if !Path::new(&icon).is_absolute() {
                return json!({ "emoji": icon, "chosen": true });
            }
            if let Some(url) = as_url(Path::new(&icon)) {
                return json!({ "url": url, "chosen": true });
            }
        }
        if let Some(url) = placed(&project).and_then(|(file, _)| as_url(&file)) {
            return json!({ "url": url });
        }
        let icons = app.state::<Icons>();
        let known = icons.0.lock().unwrap().get(&project).cloned();
        let found = known.unwrap_or_else(|| {
            let found = own(&project);
            icons.0.lock().unwrap().insert(project, found.clone());
            found
        });
        json!({ "url": found.and_then(|f| as_url(&f)) })
    };
    tauri::async_runtime::spawn_blocking(look).await.unwrap_or_default()
}

/// Use `icon` for the project of `session`: an emoji, a picture `save_icon` kept, or empty for its own.
/// Returns what the user had chosen before.
#[tauri::command]
pub async fn set_agent_icon(app: AppHandle, session: String, icon: String) -> Result<String, String> {
    let project = project_of(&app, &session).await.ok_or("This chat has no folder yet.")?;
    if !Path::new(&icon).is_absolute() && icon.chars().count() > crate::looks::BADGE_CHARS {
        return Err("One emoji, or a letter or two.".into());
    }
    let before = {
        let state = app.state::<AppState>();
        let mut cfg = state.config.lock().unwrap();
        let project = project.to_string_lossy().into_owned();
        let before = if icon.is_empty() { cfg.icons.remove(&project) } else { cfg.icons.insert(project, icon) };
        crate::settings_window::persist(&cfg);
        before
    };
    let _ = app.emit("ma://icon", ());
    crate::dock::changed(&app);
    Ok(before.unwrap_or_default())
}

/// Keep the picture in the request's body to use as an icon; returns where.
#[tauri::command]
pub fn save_icon(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("no picture".into()) };
    let dir = dirs::config_dir().ok_or("no settings folder")?.join("mouse-alerts").join("icons");
    Ok(crate::pictures::save(&dir, bytes)?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_icon_nearest_the_root() {
        let dir = std::env::temp_dir().join(format!("ma-icons-{}", std::process::id()));
        let put = |name: &str| {
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        };
        put("node_modules/a/icon.svg");
        put("other/.git/HEAD");
        put("other/icon.svg");
        put("src/main.rs");
        assert_eq!(own(&dir), None);
        put("app/icons/icon.png");
        assert_eq!(own(&dir), Some(dir.join("app/icons/icon.png")));
        put("public/favicon.ico");
        put("public/favicon.svg");
        assert_eq!(own(&dir), Some(dir.join("public/favicon.svg")));
        assert_eq!(placed(&dir), None);
        put(".mouse-alerts/icon.png");
        assert_eq!(placed(&dir).unwrap().0, dir.join(".mouse-alerts/icon.png"));
        put(".git/HEAD");
        assert_eq!(root(&dir.join("app/icons")), dir);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lists_a_worktree_under_its_project_but_not_a_folder_of_projects() {
        let home = std::env::temp_dir().join(format!("ma-listed-{}", std::process::id()));
        let game = home.join("Git Repos/Game");
        let tree = game.join(".worktrees/fix");
        std::fs::create_dir_all(tree.join("src")).unwrap();
        for git in [home.join(".git"), game.join(".git"), tree.join(".git")] {
            std::fs::write(git, "x").unwrap();
        }
        assert_eq!(outermost(&tree.join("src"), &home), game);
        assert_eq!(outermost(&game, &home), game);
        assert_eq!(outermost(&home.join("Git Repos"), &home), home.join("Git Repos"));
        assert_eq!(listed_as(&tree), None);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
