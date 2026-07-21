//! Optional Codex Cloud polling adapter. The CLI surface is experimental, so JSON parsing and
//! process handling live here instead of leaking cloud-specific assumptions into the daemon.

use crate::presenter::TauriPresenter;
use crate::settings_window::AppState;
use protocol::{Request, RequestKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const POLL_INTERVAL: Duration = Duration::from_secs(30);
const DISABLED_INTERVAL: Duration = Duration::from_secs(3);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
struct CloudTask {
    id: String,
    status: String,
    title: String,
    project: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attention {
    Ready,
    Failed,
    NeedsInput,
}

fn attention(status: &str) -> Option<Attention> {
    let s = status.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    match s.as_str() {
        "completed" | "complete" | "succeeded" | "success" | "done" | "ready" => {
            Some(Attention::Ready)
        }
        "failed" | "failure" | "error" | "cancelled" | "canceled" => Some(Attention::Failed),
        "blocked" | "needs_input" | "waiting_for_input" | "requires_action" => {
            Some(Attention::NeedsInput)
        }
        _ => None,
    }
}

fn string_field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| v.get(*key).and_then(Value::as_str))
}

fn named_object(v: &Value, key: &str) -> Option<String> {
    let value = v.get(key)?;
    value.as_str().map(String::from).or_else(|| {
        string_field(value, &["name", "full_name", "fullName", "slug"]).map(String::from)
    })
}

fn parse_task(v: &Value) -> Option<CloudTask> {
    let id = string_field(v, &["id", "task_id", "taskId"])?;
    let status = string_field(v, &["status", "state", "task_status", "taskStatus"])?;
    let title = string_field(v, &["title", "name", "query", "prompt", "description"])
        .unwrap_or("Codex Cloud task");
    let project = named_object(v, "repository")
        .or_else(|| named_object(v, "repo"))
        .or_else(|| named_object(v, "project"))
        .unwrap_or_else(|| "Codex Cloud".into());
    Some(CloudTask {
        id: id.to_string(),
        status: status.to_string(),
        title: title.chars().take(500).collect(),
        project,
    })
}

fn task_values(value: &Value) -> Vec<&Value> {
    if let Some(items) = value.as_array() {
        return items.iter().collect();
    }
    for key in ["tasks", "items", "results", "data"] {
        if let Some(child) = value.get(key) {
            let found = task_values(child);
            if !found.is_empty() {
                return found;
            }
        }
    }
    if value.is_object() {
        vec![value]
    } else {
        Vec::new()
    }
}

fn parse_tasks(stdout: &str) -> Result<Vec<CloudTask>, String> {
    if let Ok(value) = serde_json::from_str::<Value>(stdout) {
        return Ok(task_values(&value)
            .into_iter()
            .filter_map(parse_task)
            .collect());
    }
    // Some experimental CLI builds emit one JSON object per line.
    let tasks: Vec<CloudTask> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .flat_map(|value| {
            task_values(&value)
                .into_iter()
                .filter_map(parse_task)
                .collect::<Vec<_>>()
        })
        .collect();
    if tasks.is_empty() {
        Err("Codex returned unrecognized JSON".into())
    } else {
        Ok(tasks)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Tracker {
    states: HashMap<String, String>,
    #[serde(skip)]
    initialized: bool,
}

impl Tracker {
    fn observe(&mut self, tasks: &[CloudTask]) -> Vec<CloudTask> {
        if !self.initialized {
            self.states
                .extend(tasks.iter().map(|t| (t.id.clone(), t.status.clone())));
            self.initialized = true;
            return Vec::new(); // establish a baseline; don't alert for old completed work
        }
        let mut alerts = Vec::new();
        for task in tasks {
            let changed = self
                .states
                .get(&task.id)
                .map_or(true, |old| old != &task.status);
            if changed && attention(&task.status).is_some() {
                alerts.push(task.clone());
            }
            self.states.insert(task.id.clone(), task.status.clone());
        }
        // Forget tasks that fell off the CLI's recent list so the state file stays bounded.
        self.states
            .retain(|id, _| tasks.iter().any(|t| &t.id == id));
        alerts
    }
}

fn tracker_path() -> Option<std::path::PathBuf> {
    Some(
        dirs::config_dir()?
            .join("mouse-alerts")
            .join("codex-cloud-state.json"),
    )
}

fn load_tracker() -> Tracker {
    let Some(path) = tracker_path() else {
        return Tracker::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Tracker::default();
    };
    let Ok(mut tracker) = serde_json::from_str::<Tracker>(&text) else {
        return Tracker::default();
    };
    tracker.initialized = true;
    tracker
}

fn save_tracker(tracker: &Tracker) {
    let Some(path) = tracker_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(tracker) {
        let _ = std::fs::write(path, text);
    }
}

fn set_status(app: &AppHandle, status: impl Into<String>) {
    *app.state::<AppState>().codex_cloud_status.lock().unwrap() = status.into();
}

/// The extension bundles the same CLI but does not necessarily add it to the login-time PATH
/// inherited by an autostarted tray app. Prefer the newest installed VS Code bundle when found.
fn bundled_codex_path() -> Option<std::path::PathBuf> {
    let home = dirs::home_dir()?;
    let mut candidates = Vec::new();
    for root in [
        home.join(".vscode").join("extensions"),
        home.join(".vscode-insiders").join("extensions"),
    ] {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.starts_with("openai.chatgpt-") {
                continue;
            }
            let exe = entry
                .path()
                .join("bin")
                .join("windows-x86_64")
                .join("codex.exe");
            if exe.is_file() {
                candidates.push(exe);
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

async fn codex_output(executable: &std::path::Path) -> std::io::Result<std::process::Output> {
    let mut command = tokio::process::Command::new(executable);
    // Codex may create a diagnostic error.log in its working directory. Keep that runtime
    // artifact with Mouse Alerts' app data instead of beside the installed executable.
    if let Some(dir) = dirs::config_dir().map(|d| d.join("mouse-alerts")) {
        let _ = std::fs::create_dir_all(&dir);
        command.current_dir(dir);
    }
    command
        .args(["cloud", "list", "--json", "--limit", "20"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true); // a timed-out fetch must not leave codex.exe running
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.as_std_mut().creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    tokio::time::timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "codex timed out"))?
}

async fn fetch_tasks() -> Result<Vec<CloudTask>, String> {
    let bundled = bundled_codex_path();
    let mut result =
        codex_output(bundled.as_deref().unwrap_or(std::path::Path::new("codex"))).await;
    // `npm i -g @openai/codex` installs only a `codex.cmd` shim, which CreateProcess
    // won't resolve from the bare name.
    if bundled.is_none() && matches!(&result, Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        result = codex_output(std::path::Path::new("codex.cmd")).await;
    }
    let output = result.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "Codex CLI not found".to_string(),
        std::io::ErrorKind::TimedOut => "Codex command timed out".to_string(),
        _ => format!("Could not run Codex: {e}"),
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("login")
            || lower.contains("sign in")
            || lower.contains("unauthorized")
            || lower.contains("auth")
        {
            return Err("sign in to Codex first".into());
        }
        // The status line is one line tall; keep only the first line of a CLI stack trace.
        let first = stderr.lines().next().unwrap_or("").chars().take(200).collect::<String>();
        return Err(if first.is_empty() {
            "Codex cloud list failed".into()
        } else {
            first
        });
    }
    parse_tasks(&String::from_utf8_lossy(&output.stdout))
}

fn notification(task: CloudTask) -> Request {
    let (summary, prefix) = match attention(&task.status) {
        Some(Attention::Ready) => ("Codex Cloud task is ready", "Completed"),
        Some(Attention::Failed) => ("Codex Cloud task needs attention", "Failed"),
        Some(Attention::NeedsInput) => ("Codex Cloud task needs input", "Waiting"),
        None => ("Codex Cloud task changed", "Updated"),
    };
    Request {
        kind: RequestKind::Notification,
        project: task.project,
        project_dir: String::new(),
        tool: String::new(),
        summary: summary.into(),
        detail: format!("{prefix}: {}", task.title),
        last_message: String::new(),
        has_background_tasks: false,
        options: Vec::new(),
        questions: Vec::new(),
        recent_messages: Vec::new(),
    }
}

pub async fn run(app: AppHandle, presenter: Arc<TauriPresenter>) -> ! {
    let mut tracker = load_tracker();
    loop {
        let enabled = app
            .state::<AppState>()
            .config
            .lock()
            .unwrap()
            .codex_cloud_enabled;
        if !enabled {
            set_status(&app, "disabled");
            tokio::time::sleep(DISABLED_INTERVAL).await;
            continue;
        }

        set_status(&app, "checking…");
        match fetch_tasks().await {
            Ok(tasks) => {
                let alerts = tracker.observe(&tasks);
                save_tracker(&tracker);
                set_status(&app, format!("watching ({} recent tasks)", tasks.len()));
                for task in alerts {
                    let request = notification(task);
                    let cfg = app.state::<AppState>().config.lock().unwrap().clone();
                    let presenter = presenter.clone();
                    tauri::async_runtime::spawn(async move {
                        // No foreground info on purpose: suppress_in_vscode would silently
                        // drop the alert, and unlike pipe alerts there is no terminal
                        // prompt to fall back to — the transition is already consumed.
                        let _ = server::handle_request(request, &cfg, None, presenter.as_ref())
                            .await;
                    });
                }
            }
            Err(error) => set_status(&app, error),
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_array_and_wrapped_cli_shapes() {
        let array = r#"[{"id":"a","status":"running","title":"A"}]"#;
        assert_eq!(parse_tasks(array).unwrap()[0].id, "a");
        let wrapped = json!({"data":{"tasks":[{
            "taskId":"b", "state":"completed", "prompt":"Fix it",
            "repository":{"full_name":"owner/repo"}
        }]}})
        .to_string();
        let task = &parse_tasks(&wrapped).unwrap()[0];
        assert_eq!(task.project, "owner/repo");
        assert_eq!(task.title, "Fix it");
    }

    #[test]
    fn tracker_seeds_then_emits_only_attention_transitions() {
        let mut tracker = Tracker::default();
        let running = CloudTask {
            id: "1".into(),
            status: "running".into(),
            title: "x".into(),
            project: "p".into(),
        };
        assert!(tracker.observe(std::slice::from_ref(&running)).is_empty());
        assert!(tracker.observe(std::slice::from_ref(&running)).is_empty());
        let done = CloudTask {
            status: "completed".into(),
            ..running.clone()
        };
        assert_eq!(
            tracker.observe(std::slice::from_ref(&done)),
            vec![done.clone()]
        );
        assert!(tracker.observe(std::slice::from_ref(&done)).is_empty());
    }

    #[test]
    fn tracker_prunes_tasks_that_left_the_list() {
        let mut tracker = Tracker::default();
        let a = CloudTask {
            id: "a".into(),
            status: "running".into(),
            title: "x".into(),
            project: "p".into(),
        };
        let b = CloudTask { id: "b".into(), ..a.clone() };
        tracker.observe(&[a.clone(), b]);
        tracker.observe(std::slice::from_ref(&a));
        assert_eq!(tracker.states.len(), 1);
        assert!(tracker.states.contains_key("a"));
    }

    #[test]
    fn recognizes_terminal_and_input_statuses() {
        assert_eq!(attention("SUCCEEDED"), Some(Attention::Ready));
        assert_eq!(attention("needs-input"), Some(Attention::NeedsInput));
        assert_eq!(attention("cancelled"), Some(Attention::Failed));
        assert_eq!(attention("in_progress"), None);
    }
}
