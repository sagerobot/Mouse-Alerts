//! The drawer beside the chat: buttons and controls for a project, which its agents describe in a file
//! (`drawer-guide.md`). They write that file, so nothing in it runs before the user has seen what it does.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use serde_json::value::RawValue;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tokio::io::AsyncReadExt;

use crate::omp::{command, CREATE_NO_WINDOW};

const FILE: &str = ".mouse-alerts/drawer.json";
const MOST_ITEMS: usize = 60;
/// Of a status, and of what a command put out.
const TEXT_CHARS: usize = 500;
const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// A command that was started here.
#[derive(Clone)]
struct Run {
    pid: u32,
    output: Arc<Mutex<Vec<u8>>>,
    /// `None` while it runs.
    worked: Arc<Mutex<Option<bool>>>,
}

#[derive(Default)]
pub struct Drawers {
    /// By project and [`what`].
    runs: Mutex<HashMap<(PathBuf, String), Run>>,
}

// ---- the file ----

/// The folder with the drawer for `folder`: its project, or for a second checkout (a worktree) without one,
/// the project that belongs to.
fn home_of(folder: &Path) -> Option<PathBuf> {
    let project = crate::icons::root(folder);
    if project.join(FILE).is_file() {
        return Some(project);
    }
    let link = std::fs::read_to_string(project.join(".git")).ok()?;
    let git = PathBuf::from(link.trim().strip_prefix("gitdir:")?.trim());
    let main = git.ancestors().find(|dir| dir.file_name().is_some_and(|n| n == ".git"))?.parent()?.to_path_buf();
    main.join(FILE).is_file().then_some(main)
}

/// `path` if it is in `project`, also once links are followed.
fn inside(project: &Path, path: &str) -> Result<PathBuf, String> {
    let wrong = || format!("{path} isn't in this project.");
    let whole = project.join(path);
    if Path::new(path).components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(wrong());
    }
    let (real, root) = (whole.canonicalize().map_err(|_| format!("There is no {path}."))?, project.canonicalize().map_err(|e| e.to_string())?);
    if real.starts_with(root) { Ok(whole) } else { Err(wrong()) }
}

fn text_of(file: &Path) -> Result<String, String> {
    if file.metadata().is_ok_and(|m| m.len() > MOST_BYTES) {
        return Err("That file is too large.".into());
    }
    std::fs::read_to_string(file).map_err(|e| e.to_string())
}

/// Where the value at `key` (`a.b.0`) is in the JSON `text`.
fn place(text: &str, key: &str) -> Option<Range<usize>> {
    let mut at: &str = text.trim_start_matches('\u{feff}');
    for part in key.split('.') {
        let next: &RawValue = match part.parse::<usize>() {
            Ok(n) if at.trim_start().starts_with('[') => serde_json::from_str::<Vec<&RawValue>>(at).ok()?.get(n).copied()?,
            _ => serde_json::from_str::<HashMap<String, &RawValue>>(at).ok()?.get(part).copied()?,
        };
        at = next.get();
    }
    let start = at.as_ptr() as usize - text.as_ptr() as usize;
    Some(start..start + at.len())
}

fn value_at(project: &Path, file: &str, key: &str) -> Result<Value, String> {
    let text = text_of(&inside(project, file)?)?;
    let at = place(&text, key).ok_or_else(|| format!("There is no {key} in {file}."))?;
    serde_json::from_str(&text[at]).map_err(|e| e.to_string())
}

fn field<'a>(item: &'a Value, name: &str) -> &'a str {
    item[name].as_str().unwrap_or_default()
}

fn needs<'a>(item: &'a Value, name: &str) -> Result<&'a str, String> {
    Some(field(item, name)).filter(|v| !v.is_empty()).ok_or_else(|| format!("It has no \"{name}\"."))
}

/// What the user agrees to: the same words again mean the same thing.
fn what(item: &Value) -> Option<String> {
    match field(item, "type") {
        "run" => Some(json!(["run", field(item, "run"), field(item, "in"), item["terminal"] == true]).to_string()),
        "open" if !is_web(field(item, "target")) => Some(json!(["open", field(item, "target")]).to_string()),
        _ => None,
    }
}

fn is_web(target: &str) -> bool {
    target.starts_with("https://") || target.starts_with("http://")
}

/// Controls stay out of the folders where programs keep how they work.
fn controlled(project: &Path, file: &str) -> Result<PathBuf, String> {
    if !file.ends_with(".json") || file == FILE || file.split(['/', '\\']).any(|part| part.starts_with('.') && part != ".mouse-alerts") {
        return Err(format!("A control can't change {file}."));
    }
    inside(project, file)
}

/// Add to `item` what it shows now.
fn fill_in(project: &Path, item: &mut Value) -> Result<(), String> {
    needs(item, "label")?;
    match field(item, "type") {
        "run" => {
            needs(item, "run")?;
            if !field(item, "in").is_empty() {
                inside(project, field(item, "in"))?;
            }
        }
        "open" => {
            let target = needs(item, "target")?;
            if !is_web(target) {
                inside(project, target)?;
            }
        }
        "ask" => { needs(item, "text")?; }
        "heading" => {}
        kind @ ("switch" | "slider" | "choice") => {
            let (file, key) = (needs(item, "file")?, needs(item, "key")?);
            controlled(project, file)?;
            let value = value_at(project, file, key)?;
            let fits = match kind {
                "switch" => value.is_boolean(),
                "slider" => value.is_number() && item["min"].as_f64().zip(item["max"].as_f64()).is_some_and(|(min, max)| min < max),
                _ => item["options"].as_array().is_some_and(|all| all.iter().all(|o| o.is_string() || o.is_number())),
            };
            if !fits {
                return Err(match kind {
                    "switch" => format!("{key} is neither true nor false."),
                    "slider" => format!("{key} has to be a number, with a \"min\" and a \"max\"."),
                    _ => "Its \"options\" have to be a list of words or numbers.".into(),
                });
            }
            item["value"] = value;
        }
        "status" => {
            let file = needs(item, "file")?;
            let path = inside(project, file)?;
            let text = match field(item, "key") {
                "" => text_of(&path)?,
                key => match value_at(project, file, key)? {
                    Value::String(text) => text,
                    other => other.to_string(),
                },
            };
            item["text"] = json!(text.trim().chars().take(TEXT_CHARS).collect::<String>());
            item["at"] = json!(changed(&path));
        }
        "picture" => {
            let path = inside(project, needs(item, "file")?)?;
            item["at"] = json!(changed(&path));
            item["path"] = json!(path);
        }
        "" => return Err("It has no \"type\".".into()),
        other => return Err(format!("There is no type \"{other}\".")),
    }
    Ok(())
}

/// In ms since 1970.
fn changed(file: &Path) -> u64 {
    file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

fn items(project: &Path) -> Result<Value, String> {
    let text = text_of(&project.join(FILE))?;
    let mut drawer: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("drawer.json has a mistake: {e}"))?;
    let all = drawer["items"].as_array_mut().ok_or("drawer.json has no list of \"items\".")?;
    all.truncate(MOST_ITEMS);
    for item in all {
        if !item.is_object() {
            *item = json!({ "problem": "This isn't an item." });
        } else if let Err(problem) = fill_in(project, item) {
            item["problem"] = json!(problem);
        }
    }
    Ok(drawer)
}

// ---- what the user agreed to ----

fn agreed_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("drawers.json"))
}

type Agreed = HashMap<String, HashSet<String>>;

fn agreed() -> Agreed {
    agreed_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn agree(project: &Path, what: String) -> Result<(), String> {
    let mut all = agreed();
    all.entry(project.to_string_lossy().into_owned()).or_default().insert(what);
    let file = agreed_file().ok_or("no settings folder")?;
    crate::store::replace(&file, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

// ---- the page ----

async fn project_of(app: &AppHandle, session: &str) -> Option<PathBuf> {
    let folder = crate::icons::folder_of(app, session).await?;
    tauri::async_runtime::spawn_blocking(move || home_of(Path::new(&folder))).await.ok().flatten()
}

/// The drawer of the project of `session`: `Drawer` in `drawer.ts`. Null when there is no project.
#[tauri::command]
pub async fn drawer(app: AppHandle, session: String) -> Value {
    let Some(folder) = crate::icons::folder_of(&app, &session).await else { return Value::Null };
    let look = move || {
        let Some(project) = home_of(Path::new(&folder)) else {
            return json!({ "project": crate::icons::root(Path::new(&folder)), "items": [], "missing": true });
        };
        let mut drawer = items(&project).unwrap_or_else(|error| json!({ "items": [], "error": error }));
        let agreed = agreed().remove(&*project.to_string_lossy()).unwrap_or_default();
        let runs = app.state::<Drawers>().runs.lock().unwrap().clone();
        for item in drawer["items"].as_array_mut().into_iter().flatten() {
            let Some(what) = what(item) else { continue };
            item["agreed"] = json!(agreed.contains(&what));
            if let Some(run) = runs.get(&(project.clone(), what)) {
                let output = run.output.lock().unwrap();
                item["output"] = json!(tail(&String::from_utf8_lossy(&output)));
                item["state"] = json!(match *run.worked.lock().unwrap() { None => "running", Some(true) => "worked", Some(false) => "failed" });
            }
        }
        drawer["project"] = json!(project);
        drawer
    };
    tauri::async_runtime::spawn_blocking(look).await.unwrap_or_default()
}

fn tail(text: &str) -> String {
    let text = text.trim();
    let from = text.char_indices().rev().nth(TEXT_CHARS - 1).map_or(0, |(at, _)| at);
    text[from..].to_string()
}

/// The item of the file that `item` was, so that nothing else can be asked for.
async fn found(app: &AppHandle, session: &str, item: &Value) -> Result<(PathBuf, Value), String> {
    let project = project_of(app, session).await.ok_or("This project has no drawer any more.")?;
    let same = |other: &Value| ["type", "run", "in", "terminal", "target", "file", "key"].iter().all(|k| other[k] == item[k]);
    let all = items(&project)?;
    let found = all["items"].as_array().into_iter().flatten().find(|i| same(i)).cloned();
    let found = found.ok_or("This was just changed. Have another look at it.")?;
    match found["problem"].as_str() {
        Some(problem) => Err(problem.into()),
        None => Ok((project, found)),
    }
}

/// Run or open `item`. `agree`: the user has seen what that does, and wants it from now on.
#[tauri::command]
pub async fn drawer_do(app: AppHandle, session: String, item: Value, agree: bool) -> Result<(), String> {
    let (project, item) = found(&app, &session, &item).await?;
    let what = what(&item);
    if let Some(what) = &what {
        if agree {
            self::agree(&project, what.clone())?;
        } else if !agreed().get(&*project.to_string_lossy()).is_some_and(|a| a.contains(what)) {
            return Err("You haven't agreed to this yet.".into());
        }
    }
    match (field(&item, "type"), what) {
        ("open", None) => open::that_detached(field(&item, "target")).map_err(|e| e.to_string()),
        ("open", _) => open::that_detached(inside(&project, field(&item, "target"))?).map_err(|e| e.to_string()),
        ("run", Some(what)) => run(&app, project, &item, what),
        _ => Err("There is nothing to run.".into()),
    }
}

fn run(app: &AppHandle, project: PathBuf, item: &Value, what: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let folder = match field(item, "in") {
        "" => project.clone(),
        folder => inside(&project, folder)?,
    };
    let line = field(item, "run");
    let mut cmd = command("cmd.exe");
    cmd.current_dir(folder);
    if item["terminal"] == true {
        // Its window stays when something went wrong, to read what.
        cmd.raw_arg(format!("/D /S /C \"{line} || pause\"")).creation_flags(CREATE_NEW_CONSOLE);
        return cmd.spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    let key = (project, what);
    let drawers = app.state::<Drawers>();
    let mut runs = drawers.runs.lock().unwrap();
    if runs.get(&key).is_some_and(|r| r.worked.lock().unwrap().is_none()) {
        return Err("It is running already.".into());
    }
    cmd.raw_arg(format!("/D /S /C \"{line}\""));
    let mut cmd = tokio::process::Command::from(cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    let _in_runtime = tauri::async_runtime::handle().inner().enter();
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let run = Run { pid: child.id().unwrap_or_default(), output: Arc::default(), worked: Arc::default() };
    follow(child.stdout.take().unwrap(), run.output.clone());
    follow(child.stderr.take().unwrap(), run.output.clone());
    let worked = run.worked.clone();
    runs.insert(key, run);
    tauri::async_runtime::spawn(async move {
        let how = child.wait().await.is_ok_and(|s| s.success());
        *worked.lock().unwrap() = Some(how);
    });
    Ok(())
}

/// Keep the end of what `from` says.
fn follow(mut from: impl AsyncReadExt + Unpin + Send + 'static, to: Arc<Mutex<Vec<u8>>>) {
    tauri::async_runtime::spawn(async move {
        let mut some = [0; 4096];
        while let Ok(n @ 1..) = from.read(&mut some).await {
            let mut all = to.lock().unwrap();
            all.extend_from_slice(&some[..n]);
            let much = all.len().saturating_sub(TEXT_CHARS * 4);
            all.drain(..much);
        }
    });
}

/// Stop a command that runs, with all it started.
#[tauri::command]
pub async fn drawer_stop(app: AppHandle, session: String, item: Value) -> Result<(), String> {
    let project = project_of(&app, &session).await.ok_or("This project has no drawer any more.")?;
    let what = what(&item).ok_or("It isn't running.")?;
    let key = (project, what);
    let run = app.state::<Drawers>().runs.lock().unwrap().get(&key).cloned().ok_or("It isn't running.")?;
    if run.worked.lock().unwrap().is_some() {
        return Ok(()); // its number may be another program's by now
    }
    let mut kill = tokio::process::Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &run.pid.to_string()]).creation_flags(CREATE_NO_WINDOW);
    kill.output().await.map_err(|e| e.to_string())?;
    app.state::<Drawers>().runs.lock().unwrap().remove(&key); // or it would say that it failed
    Ok(())
}

/// Give the value that the control `item` is for another one.
#[tauri::command]
pub async fn drawer_set(app: AppHandle, session: String, item: Value, value: Value) -> Result<(), String> {
    let (project, item) = found(&app, &session, &item).await?;
    let fits = match field(&item, "type") {
        "switch" => value.is_boolean(),
        "slider" => value.as_f64().is_some_and(|v| (item["min"].as_f64().unwrap_or(v)..=item["max"].as_f64().unwrap_or(v)).contains(&v)),
        "choice" => item["options"].as_array().is_some_and(|all| all.contains(&value)),
        _ => false,
    };
    if !fits {
        return Err("That doesn't fit.".into());
    }
    set(&controlled(&project, field(&item, "file"))?, field(&item, "key"), &value)
}

fn set(file: &Path, key: &str, value: &Value) -> Result<(), String> {
    let mut text = text_of(file)?;
    let at = place(&text, key).ok_or_else(|| format!("There is no {key} in it any more."))?;
    text.replace_range(at, &value.to_string());
    std::fs::write(file, text).map_err(|e| e.to_string())
}

// ---- for the agents ----

fn guide_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("drawer-guide.md"))
}

/// Put the guide where agents can read it.
pub fn write_guide() {
    if let Some(file) = guide_file() {
        let _ = std::fs::write(file, include_str!("../drawer-guide.md"));
    }
}

/// Where it is.
#[tauri::command]
pub fn drawer_guide() -> Option<PathBuf> {
    guide_file()
}

/// What agents are told of it.
pub fn rule() -> Option<String> {
    let guide = guide_file()?;
    Some(format!("The user has a drawer beside this chat, with buttons and controls for the project. When you make something \
        they will want to launch, look at or adjust again, offer to put it there: {} says how. It also says where the project's icon goes, which the user sees on the bubble of this chat.", guide.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn project(files: &[(&str, &str)]) -> Folder {
        let dir = std::env::temp_dir().join(format!("drawer-{}", uuid::Uuid::new_v4()));
        for (name, text) in files {
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        Folder(dir)
    }

    #[test]
    fn a_control_changes_only_its_value() {
        let text = "\u{feff}{\r\n\t\"a\": { \"é\": [1, {\"on\": false}] },  \"b\" : 2.50\r\n}\r\n";
        let dir = project(&[("x.json", text)]);
        let file = dir.0.join("x.json");
        set(&file, "a.é.1.on", &json!(true)).unwrap();
        set(&file, "b", &json!("a \"word\"")).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text.replace("false", "true").replace("2.50", r#""a \"word\"""#));
        assert!(set(&file, "a.none", &json!(1)).is_err() && set(&file, "b.c", &json!(1)).is_err());
    }

    #[test]
    fn stays_in_the_project() {
        let dir = project(&[("in/config.json", "{}"), (".omp/settings.json", "{}"), (FILE, "{}")]);
        let outside = project(&[("secret.json", "{}")]);
        assert!(controlled(&dir.0, "in/config.json").is_ok());
        for wrong in ["../secret.json", "in/../../x.json", "/Windows/win.ini", "C:\\Windows\\win.ini", "\\\\server\\x.json", ".omp/settings.json", FILE, "in/none.json"] {
            assert!(controlled(&dir.0, wrong).is_err(), "{wrong}");
        }
        if std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(dir.0.join("link")).arg(&outside.0).output().is_ok_and(|o| o.status.success()) {
            assert!(inside(&dir.0, "link/secret.json").is_err());
            std::fs::remove_dir(dir.0.join("link")).unwrap();
        }
    }

    #[test]
    fn the_guides_example_works_and_mistakes_are_told() {
        let guide = include_str!("../drawer-guide.md").replace("\r\n", "\n");
        let example = guide.split("```json\n").nth(1).unwrap().split("```").next().unwrap();
        let config = r#"{ "render": { "night": true }, "player": { "speed": 4 }, "quality": "low" }"#;
        let dir = project(&[(FILE, example), ("config/dev.json", config), ("game/x", ""), ("reports/latest.html", ""), (".mouse-alerts/build.txt", "Fine\n"), ("art/latest.png", "")]);
        let all = items(&dir.0).unwrap();
        let all = all["items"].as_array().unwrap();
        assert_eq!(all.iter().filter_map(|i| i["problem"].as_str()).collect::<Vec<_>>(), [""; 0]);
        assert_eq!((&all[5]["value"], &all[6]["value"], &all[8]["text"]), (&json!(true), &json!(4), &json!("Fine")));

        std::fs::write(dir.0.join(FILE), r#"{ "items": [7, { "type": "dance", "label": "x" }, { "type": "run", "label": "x" }, { "type": "slider", "label": "x", "file": "config/dev.json", "key": "quality", "min": 1, "max": 2 }] }"#).unwrap();
        assert!(items(&dir.0).unwrap()["items"].as_array().unwrap().iter().all(|i| i["problem"].is_string()));
        std::fs::write(dir.0.join(FILE), "{ oops").unwrap();
        assert!(items(&dir.0).unwrap_err().contains("mistake"));
    }

    #[test]
    fn another_command_has_to_be_agreed_to_again() {
        let one = json!({ "type": "run", "label": "a", "run": "npm start" });
        let mut other = one.clone();
        other["label"] = json!("b");
        assert_eq!(what(&one), what(&other));
        for (key, value) in [("run", json!("npm start & x")), ("in", json!("y")), ("terminal", json!(true))] {
            let mut other = one.clone();
            other[key] = value;
            assert_ne!(what(&one), what(&other));
        }
        assert_eq!(what(&json!({ "type": "open", "target": "https://a.b" })), None);
        assert!(what(&json!({ "type": "open", "target": "a.exe" })).is_some());
    }

    #[test]
    fn a_second_checkout_has_the_drawer_of_the_first() {
        let dir = project(&[(FILE, "{}"), (".git/worktrees/two/HEAD", ""), (".trees/two/src/x", "")]);
        let two = dir.0.join(".trees/two");
        std::fs::write(two.join(".git"), format!("gitdir: {}/.git/worktrees/two\n", dir.0.to_string_lossy().replace('\\', "/"))).unwrap();
        let found = home_of(&two.join("src")).unwrap();
        assert_eq!(found.canonicalize().unwrap(), dir.0.canonicalize().unwrap());
        std::fs::create_dir_all(two.join(".mouse-alerts")).unwrap();
        std::fs::write(two.join(FILE), "{}").unwrap();
        assert_eq!(home_of(&two.join("src")).unwrap(), two);
    }
}
