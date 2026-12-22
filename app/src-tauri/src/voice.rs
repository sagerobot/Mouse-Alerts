//! Talking to agents, and having them read out. OMP does both on this PC. Hearing needs an OMP that stays open,
//! which gets a moment to wait for the next time; reading aloud is a short run for each bit of text.

use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};

use crate::omp::{command, program, CREATE_NO_WINDOW};
use crate::settings_window::AppState;

/// The first time, it downloads the model to hear with.
const READY: Duration = Duration::from_secs(20 * 60);
/// How long it may take over the last words.
const LAST_WORDS: Duration = Duration::from_secs(30);
/// It takes up memory, so it goes when it wasn't used for this long.
const IDLE: Duration = Duration::from_secs(5 * 60);
const SAY: Duration = Duration::from_secs(5 * 60);
const MOST_CHARS: usize = 2_000;

#[derive(Default)]
pub struct Voice {
    ears: tokio::sync::Mutex<Ears>,
    /// Ends the dictation that is going on; so does putting another one here.
    stop: Mutex<Option<oneshot::Sender<()>>>,
}

#[derive(Default)]
struct Ears {
    omp: Option<Omp>,
    /// How often it was used.
    uses: u64,
}

struct Omp {
    _child: Child,
    to: ChildStdin,
    said: mpsc::Receiver<Vec<u8>>,
}

impl Omp {
    fn start() -> Result<Self, String> {
        let omp = program("omp").ok_or("OMP isn't installed on this PC.")?;
        // On top of the user's own settings, for this run only.
        let settings = dirs::config_dir().ok_or("no settings folder")?.join("mouse-alerts").join("voice.yml");
        std::fs::write(&settings, "stt:\n  enabled: true\n").map_err(|e| e.to_string())?;
        let mut command = Command::from(command(omp));
        command.args(["--mode", "rpc-ui", "--no-session", "--no-extensions", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp", "--no-tools", "--config"])
            .arg(settings).current_dir(dirs::home_dir().unwrap_or_default());
        let mut child = quiet(&mut command).stdin(Stdio::piped()).spawn().map_err(|e| format!("OMP didn't start: {e}"))?;
        let (to, said) = (child.stdin.take().unwrap(), crate::host::lines(child.stdout.take().unwrap()));
        Ok(Self { _child: child, to, said })
    }

    async fn send(&mut self, frame: Value) -> Result<(), String> {
        let line = format!("{frame}\n");
        async { self.to.write_all(line.as_bytes()).await?; self.to.flush().await }.await.map_err(|e| e.to_string())
    }

    /// Listen until `stop`; what is heard goes to `window` as it comes. Returns all of it.
    async fn listen(&mut self, window: &WebviewWindow, stop: &mut oneshot::Receiver<()>) -> Result<String, String> {
        let capture = uuid::Uuid::new_v4().to_string();
        self.send(json!({ "id": "start", "type": "dictation_start", "captureId": capture })).await?;
        let mut until = tokio::time::Instant::now() + READY;
        let (mut is_ready, mut is_stopping) = (false, false);
        loop {
            // It hears for as long as the user talks; only getting ready and the last words have an end.
            let line = tokio::select! {
                line = self.said.recv() => line.ok_or("OMP stopped.")?,
                _ = &mut *stop, if !is_stopping => {
                    if !is_ready {
                        return Err(String::new());
                    }
                    is_stopping = true;
                    until = tokio::time::Instant::now() + LAST_WORDS;
                    self.send(json!({ "id": "stop", "type": "dictation_stop" })).await?;
                    continue;
                }
                _ = tokio::time::sleep_until(until), if !is_ready || is_stopping => return Err("It took too long.".into()),
            };
            let Ok(frame) = serde_json::from_slice::<Value>(&line) else { continue };
            if frame["type"] == "response" && frame["id"] == "start" && frame["success"] == false {
                return Err(why(&frame));
            }
            if frame["captureId"] != capture.as_str() {
                continue;
            }
            let told = match frame["type"].as_str().unwrap_or_default() {
                "dictation_state" => {
                    is_ready |= frame["state"] == "recording";
                    json!({ "state": frame["state"] })
                }
                "dictation_transcript" => json!({ "text": frame["text"] }),
                "dictation_levels" => {
                    // Never go on where the user can't see that it hears them.
                    if !is_stopping && !window.is_visible().unwrap_or(false) {
                        is_stopping = true;
                        until = tokio::time::Instant::now() + LAST_WORDS;
                        self.send(json!({ "id": "stop", "type": "dictation_stop" })).await?;
                    }
                    json!({ "level": frame["level"] })
                }
                "dictation_end" if frame["error"].is_null() => return Ok(frame["text"].as_str().unwrap_or_default().to_string()),
                "dictation_end" => return Err(why(&frame)),
                _ => continue,
            };
            let _ = window.emit_to(window.label(), "ma://dictation", told);
        }
    }
}

fn why(frame: &Value) -> String {
    frame["error"].as_str().or(frame["error"]["message"].as_str()).unwrap_or("OMP couldn't listen.").to_string()
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).kill_on_drop(true)
}

/// Whether the buttons for it show.
pub fn is_on(cfg: &classify::Config) -> bool {
    cfg.voice && program("omp").is_some()
}

/// Hear the user until `dictate_stop`. An empty error: they stopped it before it began.
#[tauri::command]
pub async fn dictate(app: AppHandle, window: WebviewWindow) -> Result<String, String> {
    let voice = app.state::<Voice>();
    let (stop, mut stopped) = oneshot::channel();
    *voice.stop.lock().unwrap() = Some(stop);
    let mut ears = voice.ears.lock().await; // the one before is on its last words
    let mut omp = ears.omp.take().map_or_else(Omp::start, Ok)?;
    let heard = omp.listen(&window, &mut stopped).await;
    if heard.is_ok() {
        ears.omp = Some(omp); // after an error, start over with a new one
    }
    ears.uses += 1;
    let uses = ears.uses;
    drop(ears);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(IDLE).await;
        let mut ears = app.state::<Voice>().inner().ears.lock().await;
        if ears.uses == uses {
            ears.omp = None;
        }
    });
    heard
}

#[tauri::command]
pub fn dictate_stop(voice: tauri::State<Voice>) {
    *voice.stop.lock().unwrap() = None;
}

/// The microphone OMP listens to: always the one Windows is set to.
#[tauri::command]
pub async fn microphone() -> Option<String> {
    tauri::async_runtime::spawn_blocking(foreground::default_microphone).await.ok().flatten()
}

/// `text` read aloud, as a WAV file.
#[tauri::command]
pub async fn say(app: AppHandle, text: String) -> Result<tauri::ipc::Response, String> {
    let (name, speed) = {
        let state = app.state::<AppState>();
        let cfg = state.config.lock().unwrap();
        (cfg.voice_name.clone(), cfg.voice_speed.clamp(0.8, 1.3))
    };
    let omp = program("omp").ok_or("OMP isn't installed on this PC.")?;
    let base = std::env::temp_dir().join(format!("mouse-alerts-{}", uuid::Uuid::new_v4()));
    let (from, to) = (base.with_extension("txt"), base.with_extension("wav"));
    let made = async {
        // From a file, or text that starts with a dash would be taken for a flag.
        std::fs::write(&from, text.chars().take(MOST_CHARS).collect::<String>()).map_err(|e| e.to_string())?;
        let mut command = Command::from(command(omp));
        command.arg("say").arg("--file").arg(&from).arg("--out").arg(&to)
            .args(["--voice", &name, "--speed", &speed.to_string()]).current_dir(dirs::home_dir().unwrap_or_default());
        let out = tokio::time::timeout(SAY, quiet(&mut command).stderr(Stdio::piped()).output()).await
            .map_err(|_| "It took too long.")?.map_err(|e| e.to_string())?;
        std::fs::read(&to).map_err(|_| String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("OMP couldn't read it aloud.").to_string())
    }.await;
    let _ = (std::fs::remove_file(&from), std::fs::remove_file(&to));
    made.map(tauri::ipc::Response::new)
}
