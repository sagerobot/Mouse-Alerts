//! Tray-anchored settings panel: positioning + show/hide/toggle.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use serde_json::{json, Value};
use tauri::{Emitter, Manager, PhysicalPosition};
use crate::addon::{Addon, CHOICES_RULE};
use crate::hook_setup::{self, HookStatus};

/// When the panel was last hidden by losing focus. Used to defeat the tray-click race:
/// clicking the tray while the panel is open first deactivates it (Windows fires
/// `Focused(false)` → `hide()` on mouse-down), and only then does the tray `Click`/`Up`
/// event arrive — without this guard, `toggle_settings` would see a hidden window and
/// immediately reopen it, so the tray could never close the panel.
static LAST_HIDE: Mutex<Option<Instant>> = Mutex::new(None);
const REOPEN_GUARD: Duration = Duration::from_millis(250);

/// Record that the panel was just hidden (call from the focus-loss handler).
pub fn mark_hidden() {
    *LAST_HIDE.lock().unwrap() = Some(Instant::now());
}

fn hidden_recently() -> bool {
    LAST_HIDE
        .lock()
        .unwrap()
        .map_or(false, |t| t.elapsed() < REOPEN_GUARD)
}

/// Live, app-wide settings. `config` mirrors the persisted Config (the panel-editable subset
/// is what matters here); `paused` is runtime-only (a global mute, reset on restart).
/// `sessions` maps each project dir seen via a hook to when it was last active, so the panel
/// can show how many local agent sessions are currently active.
pub struct AppState {
    pub config: Mutex<classify::Config>,
    pub paused: AtomicBool,
    /// The local AI answered last time it was asked for suggestions.
    pub ai_answers: AtomicBool,
    pub sessions: Mutex<std::collections::HashMap<String, Instant>>,
    /// Raw HWND (as isize) of the foreground window captured when the current qualifying alert
    /// was shown; the target for `exit_fullscreen` when the user clicks OK. `None` otherwise.
    pub engage_hwnd: Mutex<Option<isize>>,
    /// True when `present()` auto-paused media for a Question box (only on a real Playing→Paused
    /// transition). Read + cleared (`swap`) at box-hide to decide whether to auto-resume, gated by
    /// `stay_paused_on_hide`. Also cleared by the manual pause/play button (`toggle_media`) so the
    /// user's own control isn't fought. `engage_alert` does NOT touch it.
    pub auto_paused: AtomicBool,
    /// Set when the current box's resolution means the user is "heading to the terminal"
    /// (OK/engage click, or focusing the matching VS Code window) — in that case the
    /// box-hide handler in `present()` must NOT resume the media it auto-paused. Reset to
    /// false at the start of every `present()` so it never leaks between alerts.
    pub stay_paused_on_hide: AtomicBool,
    /// Per-project cache of the latest turn (last message, context, AI suggestions).
    /// Replaces the old daemon-wide last_message (the multi-session quick-reply bug).
    pub turns: Mutex<crate::turn_cache::TurnStore>,
    /// Which project's replies the currently-visible palette is showing (None = no palette).
    /// Gates the live `ma://palette-ai` push so a late generation for project A can never
    /// pop into a palette showing project B.
    pub palette_project: Mutex<Option<String>>,
    /// Window handle captured when the quick-reply palette was triggered; the target for
    /// `type_text` when the user clicks a response. `None` when no palette is pending.
    pub reply_hwnd: Mutex<Option<isize>>,
    /// Latest update found by a check (display info only). None = up to date / not yet checked.
    pub update: Mutex<Option<crate::updater::UpdateInfo>>,
    /// Whether an update check has completed at least once this run.
    pub update_checked: AtomicBool,
    /// The tray icon handle, so its menu can be rebuilt when an update appears.
    #[cfg_attr(not(feature = "updater"), allow(dead_code))]
    pub tray: Mutex<Option<tauri::tray::TrayIcon>>,
    /// Abort handle for the in-flight benchmark/judge run (they share this one slot — single-
    /// user semantics: starting a new run or judging aborts whatever's running). The `u64` is a
    /// unique task id so a finishing task clears ONLY its own entry: `stop_benchmark`
    /// takes+aborts unconditionally, but a natural completion compares ids first, so it can
    /// never clobber a newer run's handle.
    pub bench_abort: Mutex<Option<(u64, tokio::task::AbortHandle)>>,
    /// Active prompt-clarifier session (None = no Q&A in progress). Holds the captured VS Code
    /// hwnd, the points being asked, and whether the window has been positioned yet.
    pub enhance: Mutex<Option<crate::enhance::EnhanceSession>>,
    /// Last applied enhancement, as (hwnd, backspace count) — the exact inverse of the typed
    /// block. Cleared on use and on the next Stop turn.
    pub enhance_undo: Mutex<Option<(isize, usize)>>,
    /// Human-readable state of the optional Codex Cloud polling adapter.
    pub codex_cloud_status: Mutex<String>,
}

/// How recently a project must have fired a hook to count as an active session.
const SESSION_WINDOW: Duration = Duration::from_secs(300);

/// Record that `project_dir` is active right now (called per hook request).
pub fn record_session(state: &AppState, project_dir: &str) {
    if !project_dir.is_empty() {
        state.sessions.lock().unwrap().insert(project_dir.to_string(), Instant::now());
    }
}

/// The status-line text for the given number of active local agent sessions.
pub fn status_label(instances: usize) -> String {
    match instances {
        0 => "Listening".to_string(),
        1 => "1 agent session".to_string(),
        n => format!("{n} agent sessions"),
    }
}

#[tauri::command]
pub fn get_status(state: tauri::State<AppState>) -> String {
    let now = Instant::now();
    let n = state
        .sessions
        .lock()
        .unwrap()
        .values()
        .filter(|t| now.duration_since(**t) < SESSION_WINDOW)
        .count();
    status_label(n)
}

/// Whether a request should defer (Ask) without showing a box.
pub fn should_defer(paused: bool) -> bool { paused }

/// When set, the NEXT box is placed at screen center instead of under the cursor. Used by the
/// "Test box" preview (the cursor is usually on the tray/settings panel, which would cover it).
static CENTER_NEXT: AtomicBool = AtomicBool::new(false);
pub fn request_centered_box() { CENTER_NEXT.store(true, Ordering::Relaxed); }
pub fn take_centered_box() -> bool { CENTER_NEXT.swap(false, Ordering::Relaxed) }

/// Whether to play the alert chime. `at_terminal` = the user is focused on this project's
/// VS Code/terminal (so they already see the request and don't need a sound).
pub fn should_play_sound(sound_enabled: bool, only_when_away: bool, at_terminal: bool) -> bool {
    sound_enabled && (!only_when_away || !at_terminal)
}

#[tauri::command]
pub fn get_theme(state: tauri::State<AppState>) -> String {
    state.config.lock().unwrap().theme.clone()
}

/// Top-left for the panel window so it sits in the work area's bottom-right corner.
pub fn anchor_top_left(work: (i32, i32, i32, i32), panel: (u32, u32), margin: i32) -> (i32, i32) {
    let (left, top, right, bottom) = work;
    let x = (right - panel.0 as i32 - margin).max(left);
    let y = (bottom - panel.1 as i32 - margin).max(top);
    (x, y)
}

/// Work area of the monitor under the cursor (falls back to primary), excluding the taskbar.
/// Tauri exposes full monitor bounds, not the work area, so we approximate the taskbar with a
/// fixed inset on the edge nearest the tray (bottom on Windows). Refine later with the Win32
/// SPI_GETWORKAREA if needed.
fn cursor_work_area(app: &tauri::AppHandle) -> (i32, i32, i32, i32) {
    const TASKBAR: i32 = 48;
    let m = app
        .cursor_position()
        .ok()
        .and_then(|c| {
            app.available_monitors().ok().and_then(|ms| {
                ms.into_iter().find(|m| {
                    let p = m.position();
                    let s = m.size();
                    c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64
                        && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
                })
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = m {
        let p = m.position();
        let s = m.size();
        (p.x, p.y, p.x + s.width as i32, p.y + s.height as i32 - TASKBAR)
    } else {
        (0, 0, 1920, 1040)
    }
}

pub fn show_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let work = cursor_work_area(app);
        let size = win.outer_size().unwrap_or(tauri::PhysicalSize::new(380, 560));
        let (x, y) = anchor_top_left(work, (size.width, size.height), 12);
        let _ = win.set_position(PhysicalPosition::new(x, y));
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Show (or surface) the AI settings & benchmark window. The window is declared
/// `center: true` + `visible: false` in tauri.conf.json; hide-on-close (lib.rs)
/// means position/size persist for the life of the process.
#[tauri::command]
pub fn show_ai_window(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("ai") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn toggle_settings(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        if win.is_visible().unwrap_or(false) {
            mark_hidden();
            let _ = win.hide();
        } else if !hidden_recently() {
            // Skip the reopen if a focus-loss hide just fired (the tray click that's
            // closing the panel); a genuine open-from-closed has no recent hide.
            show_settings(app);
        }
    }
}

/// Apply one key/value to the config; returns false for unknown keys.
pub fn apply_setting(cfg: &mut classify::Config, key: &str, value: &Value) -> bool {
    match key {
        "theme"               => { if let Some(s) = value.as_str()  { cfg.theme = s.to_string(); } }
        "suppress_in_vscode"  => { if let Some(b) = value.as_bool() { cfg.suppress_in_vscode = b; } }
        "reduce_motion"       => { if let Some(b) = value.as_bool() { cfg.reduce_motion = b; } }
        "text_scale"          => { if let Some(n) = value.as_f64()  { cfg.text_scale = n; } }
        "sound_enabled"       => { if let Some(b) = value.as_bool() { cfg.sound_enabled = b; } }
        "sound_only_when_away"=> { if let Some(b) = value.as_bool() { cfg.sound_only_when_away = b; } }
        "pause_on_alert"          => { if let Some(b) = value.as_bool() { cfg.pause_on_alert = b; } }
        "exit_fullscreen_on_alert"=> { if let Some(b) = value.as_bool() { cfg.exit_fullscreen_on_alert = b; } }
        "game_mode"               => { if let Some(b) = value.as_bool() { cfg.game_mode = b; } }
        "keep_spotify_playing"    => { if let Some(b) = value.as_bool() { cfg.keep_spotify_playing = b; } }
        "answer_from_box"         => { if let Some(b) = value.as_bool() { cfg.answer_from_box = b; } }
        "dock"                    => { if let Some(b) = value.as_bool() { cfg.dock = b; } }
        "dock_messages"           => { if let Some(b) = value.as_bool() { cfg.dock_messages = b; } }
        "agent_choices"           => { if let Some(b) = value.as_bool() { cfg.agent_choices = b; } }
        "suppress_on_background_tasks" => { if let Some(b) = value.as_bool() { cfg.suppress_on_background_tasks = b; } }
        "subagent_alerts" => { if let Some(b) = value.as_bool() { cfg.subagent_alerts = b; } }
        "codex_cloud_enabled" => { if let Some(b) = value.as_bool() { cfg.codex_cloud_enabled = b; } }
        "theme_faithful" => { if let Some(b) = value.as_bool() { cfg.theme_faithful = b; } }
        "sound_volume"   => { if let Some(n) = value.as_f64()  { cfg.sound_volume = n; } }
        "sound_chime"    => { if let Some(s) = value.as_str()  { cfg.sound_chime = s.to_string(); } }
        "enhance_enabled" => { if let Some(b) = value.as_bool() { cfg.quick_reply.enhance.enabled = b; } }
        // "launch_at_login" is intentionally NOT handled here: it must go through
        // set_launch_at_login, which also toggles the OS autostart. Routing it through the
        // generic set_setting would persist the flag while leaving autostart out of sync.
        _ => return false,
    }
    true
}

/// Persist the current config to %APPDATA%\mouse-alerts\config.toml (best-effort).
pub(crate) fn persist(cfg: &classify::Config) {
    if let Some(dir) = dirs::config_dir() {
        let dir = dir.join("mouse-alerts");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = cfg.to_toml() {
            let _ = std::fs::write(dir.join("config.toml"), s);
        }
    }
}

#[tauri::command]
pub fn get_settings(state: tauri::State<AppState>) -> Value {
    let cfg = state.config.lock().unwrap();
    json!({
        "theme": cfg.theme,
        "suppressInVscode": cfg.suppress_in_vscode,
        "reduceMotion": cfg.reduce_motion,
        "textScale": cfg.text_scale,
        "soundEnabled": cfg.sound_enabled,
        "soundOnlyWhenAway": cfg.sound_only_when_away,
        "launchAtLogin": cfg.launch_at_login,
        "pauseOnAlert": cfg.pause_on_alert,
        "exitFullscreenOnAlert": cfg.exit_fullscreen_on_alert,
        "gameMode": cfg.game_mode,
        "keepSpotifyPlaying": cfg.keep_spotify_playing,
        "answerFromBox": cfg.answer_from_box,
        "dock": cfg.dock,
        "dockMessages": cfg.dock_messages,
        "agentChoices": cfg.agent_choices,
        "suppressOnBackgroundTasks": cfg.suppress_on_background_tasks,
        "subagentAlerts": cfg.subagent_alerts,
        "codexCloudEnabled": cfg.codex_cloud_enabled,
        "themeFaithful": cfg.theme_faithful,
        "soundVolume": cfg.sound_volume,
        "soundChime": cfg.sound_chime,
        "paused": state.paused.load(Ordering::Relaxed),
    })
}

/// Build the quick-reply settings JSON (kept separate so it can be unit-tested without a State).
pub fn quick_replies_json(cfg: &classify::Config) -> Value {
    let qr = &cfg.quick_reply;
    json!({
        "enabled": qr.enabled,
        "button": qr.button,
        "default": qr.default,
        "rules": qr.rule,
        "ai": {
            "enabled": qr.ai.enabled,
            "baseUrl": qr.ai.base_url,
            "model": qr.ai.model,
            "apiKey": qr.ai.api_key,
        },
        "judge": {
            "baseUrl": qr.judge.base_url,
            "model": qr.judge.model,
            "apiKey": qr.judge.api_key,
        },
        "enhance": { "enabled": qr.enhance.enabled },
    })
}

#[tauri::command]
pub fn get_quick_replies(state: tauri::State<AppState>) -> Value {
    let cfg = state.config.lock().unwrap();
    quick_replies_json(&cfg)
}

#[tauri::command]
pub fn set_quick_replies(
    state: tauri::State<AppState>,
    enabled: bool,
    button: String,
    default: Vec<String>,
    rules: Vec<classify::QuickReplyRule>,
) {
    let (enabled, button_code) = {
        let mut cfg = state.config.lock().unwrap();
        cfg.quick_reply.enabled = enabled;
        cfg.quick_reply.button = button.clone();
        cfg.quick_reply.default = default;
        cfg.quick_reply.rule = rules;
        persist(&cfg);
        (cfg.quick_reply.enabled, foreground::trigger_button_code(&cfg.quick_reply.button))
    };
    crate::mouse_hook::update(enabled, button_code);
    refresh_addons(&state);
}

/// Pure core of set_ai_settings (unit-tested without a State).
pub fn apply_ai_settings(cfg: &mut classify::Config, ai: classify::AiConfig, judge: classify::JudgeConfig) {
    cfg.quick_reply.ai = ai;
    cfg.quick_reply.judge = judge;
}

pub fn endpoint_from(ai: &classify::AiConfig) -> suggest::Endpoint {
    suggest::Endpoint { base_url: ai.base_url.clone(), model: ai.model.clone(), api_key: ai.api_key.clone() }
}

pub fn judge_endpoint_from(j: &classify::JudgeConfig) -> suggest::Endpoint {
    suggest::Endpoint { base_url: j.base_url.clone(), model: j.model.clone(), api_key: j.api_key.clone() }
}

/// "connected — N models, using X" (X = the pinned model, else the first listed).
fn connection_label(models: &[String], pinned: &str) -> String {
    let using = if pinned.is_empty() { models.first().map(String::as_str).unwrap_or("?") } else { pinned };
    format!("connected \u{2014} {} models, using {using}", models.len())
}

#[tauri::command]
pub fn set_ai_settings(
    state: tauri::State<AppState>,
    enabled: bool, base_url: String, model: String, api_key: String,
    judge_base_url: String, judge_model: String, judge_api_key: String,
) {
    let mut cfg = state.config.lock().unwrap();
    apply_ai_settings(
        &mut cfg,
        classify::AiConfig { enabled, base_url, model, api_key },
        classify::JudgeConfig { base_url: judge_base_url, model: judge_model, api_key: judge_api_key },
    );
    persist(&cfg);
}

#[tauri::command]
pub async fn ai_list_models(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let ep = {
        let cfg = state.config.lock().unwrap();
        endpoint_from(&cfg.quick_reply.ai)
    };
    suggest::list_models(&ep).await
}

#[tauri::command]
pub async fn ai_test_connection(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let (ep, pinned) = {
        let cfg = state.config.lock().unwrap();
        (endpoint_from(&cfg.quick_reply.ai), cfg.quick_reply.ai.model.clone())
    };
    let models = suggest::list_models(&ep).await?;
    if models.is_empty() {
        return Err("connected, but the server lists no models".into());
    }
    Ok(connection_label(&models, &pinned))
}

/// State of the Local AI status pill (see the status-pill design). All fields are single
/// words, so serde JSON already matches the frontend's camelCase reads.
#[derive(serde::Serialize)]
pub struct AiPillState {
    pub enabled: bool,
    pub online: bool,
    pub startable: bool,
}

/// Probe the configured AI endpoint for the status pill. Never errors to the UI: a disabled
/// or unreachable endpoint is just `online: false`. `startable` is true only when the endpoint
/// is an offline *local LM Studio* whose `lms` CLI is present.
#[tauri::command]
pub async fn probe_local_ai(state: tauri::State<'_, AppState>) -> Result<AiPillState, String> {
    let (enabled, ep, base_url) = {
        let cfg = state.config.lock().unwrap();
        let ai = &cfg.quick_reply.ai;
        (ai.enabled, endpoint_from(ai), ai.base_url.clone())
    };
    if !enabled {
        return Ok(AiPillState { enabled: false, online: false, startable: false });
    }
    let online = suggest::endpoint_reachable(&ep).await;
    let startable = !online
        && matches!(crate::local_ai::detect_backend(&base_url), crate::local_ai::Backend::LmStudio)
        && crate::local_ai::lms_available();
    Ok(AiPillState { enabled: true, online, startable })
}

/// Start the local AI server for a recognized local backend (LM Studio today). `lms server
/// start` returns within a few seconds; briefly blocking one async worker on a user click is
/// acceptable (the model preload it kicks off is backgrounded inside `start_lm_studio`).
#[tauri::command]
pub async fn start_local_ai(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let (base_url, model) = {
        let cfg = state.config.lock().unwrap();
        (cfg.quick_reply.ai.base_url.clone(), cfg.quick_reply.ai.model.clone())
    };
    match crate::local_ai::detect_backend(&base_url) {
        crate::local_ai::Backend::LmStudio => crate::local_ai::start_lm_studio(&model),
        crate::local_ai::Backend::Other => Err("no known way to start this endpoint".into()),
    }
}

#[tauri::command]
pub fn set_setting(app: tauri::AppHandle, state: tauri::State<AppState>, key: String, value: Value) {
    let (theme, text_scale, reduce_motion, theme_faithful) = {
        let mut cfg = state.config.lock().unwrap();
        if !apply_setting(&mut cfg, &key, &value) { return; }
        persist(&cfg);
        (cfg.theme.clone(), cfg.text_scale, cfg.reduce_motion, cfg.theme_faithful)
    };
    // Live-apply to the alert window.
    if let Some(box_win) = app.get_webview_window("box") {
        let _ = box_win.emit("ma://settings", json!({
            "theme": theme, "textScale": text_scale, "reduceMotion": reduce_motion,
            "themeFaithful": theme_faithful,
        }));
    }
    if matches!(key.as_str(), "dock" | "theme" | "text_scale" | "reduce_motion") {
        crate::dock::settings_changed(&app);
    }
    if key == "agent_choices" {
        refresh_addons(&state);
    }
    // A panel game-mode flip must be mirrored by the tray menu's checkmark.
    if key == "game_mode" {
        let update = state.update.lock().unwrap().clone();
        crate::refresh_tray(&app, update.as_ref());
    }
}

#[tauri::command]
pub fn set_paused(state: tauri::State<AppState>, paused: bool) {
    state.paused.store(paused, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_launch_at_login(app: tauri::AppHandle, state: tauri::State<AppState>, on: bool) {
    use tauri_plugin_autostart::ManagerExt;
    if on { let _ = app.autolaunch().enable(); } else { let _ = app.autolaunch().disable(); }
    let mut cfg = state.config.lock().unwrap();
    cfg.launch_at_login = on;
    persist(&cfg);
}

#[tauri::command]
pub fn open_config() {
    if let Some(dir) = dirs::config_dir() {
        let path = dir.join("mouse-alerts").join("config.toml");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if !path.exists() {
            let _ = std::fs::write(&path, classify::Config::default().to_toml().unwrap_or_default());
        }
        let _ = open::that(path);
    }
}

#[tauri::command]
pub fn trigger_test(app: tauri::AppHandle) {
    crate::show_test_box(&app);
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

/// The Mouse Alerts hook exe, expected next to the running daemon. `None` if not present.
fn hook_exe_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sib = exe.parent()?.join("mouse-alerts-hook.exe");
    if sib.exists() { Some(sib) } else { None }
}

fn home_dir() -> Result<std::path::PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "Could not locate your home folder".to_string())
}

/// What to ask of agents, going by the settings: nothing if the box wouldn't show the buttons.
fn agent_rule(cfg: &classify::Config) -> Option<&'static str> {
    (cfg.agent_choices && cfg.quick_reply.enabled).then_some(CHOICES_RULE)
}

fn omp_addon(state: &AppState) -> Result<Addon, String> {
    Ok(Addon::omp(&home_dir()?, agent_rule(&state.config.lock().unwrap())))
}

fn claude_addon(state: &AppState, hook_exe: &str) -> Result<Addon, String> {
    Ok(Addon::claude(&home_dir()?, hook_exe, agent_rule(&state.config.lock().unwrap())))
}

/// Bring the installed agent add-ons up to date with this version of the app and the settings.
pub fn refresh_addons(state: &AppState) {
    if let Ok(addon) = omp_addon(state) {
        addon.refresh();
    }
    if let Some(Ok(addon)) = hook_exe_path().map(|exe| claude_addon(state, &exe.to_string_lossy())) {
        addon.refresh();
    }
}

fn claude_settings_json_path() -> Option<std::path::PathBuf> {
    Some(dirs::home_dir()?.join(".claude").join("settings.json"))
}

#[tauri::command]
pub fn get_codex_cloud_status(state: tauri::State<AppState>) -> String {
    state.codex_cloud_status.lock().unwrap().clone()
}

fn codex_hooks_json_path() -> Option<std::path::PathBuf> {
    Some(dirs::home_dir()?.join(".codex").join("hooks.json"))
}

/// Read + parse a hook JSON file; absent/unparseable -> empty object.
fn read_hook_json(path: Option<std::path::PathBuf>) -> Value {
    path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

fn read_claude_settings() -> Value { read_hook_json(claude_settings_json_path()) }
fn read_codex_hooks() -> Value { read_hook_json(codex_hooks_json_path()) }

/// Read, back up to `.bak`, apply `f`, and write pretty-printed JSON.
fn write_hook_json_with(
    path: Option<std::path::PathBuf>,
    description: &str,
    f: impl FnOnce(&mut Value),
) -> Result<(), String> {
    let path = path.ok_or_else(|| format!("Could not locate {description}"))?;
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("json.bak"));
    }
    let mut settings = read_hook_json(Some(path.clone()));
    f(&mut settings);
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}


fn write_claude_settings_with(f: impl FnOnce(&mut Value)) -> Result<(), String> {
    write_hook_json_with(claude_settings_json_path(), "~/.claude/settings.json", f)
}

fn write_codex_hooks_with(f: impl FnOnce(&mut Value)) -> Result<(), String> {
    write_hook_json_with(codex_hooks_json_path(), "~/.codex/hooks.json", f)
}

#[tauri::command]
pub fn get_hook_status(state: tauri::State<AppState>) -> String {
    match hook_exe_path() {
        None => "noHook".to_string(),
        Some(exe) => {
            let exe = exe.to_string_lossy();
            let mut status = hook_setup::status(&read_claude_settings(), &exe);
            if status == HookStatus::Connected
                && !claude_addon(&state, &exe).is_ok_and(|addon| addon.is_current())
            {
                status = HookStatus::RepliesOff;
            }
            hook_setup::hook_status_str(status).to_string()
        }
    }
}

#[tauri::command]
pub fn setup_hook(state: tauri::State<AppState>) -> Result<String, String> {
    let exe = hook_exe_path().ok_or("Hook binary (mouse-alerts-hook.exe) not found next to the app.")?;
    let exe = exe.to_string_lossy().to_string();
    write_claude_settings_with(|s| hook_setup::register(s, &exe))?;
    claude_addon(&state, &exe)?.install().map_err(|e| format!("Alerts are on, but replies are not: {e}"))?;
    Ok(get_hook_status(state))
}

#[tauri::command]
pub fn remove_hook(state: tauri::State<AppState>) -> Result<String, String> {
    write_claude_settings_with(hook_setup::remove)?;
    Addon::claude(&home_dir()?, "", None).remove().map_err(|e| e.to_string())?;
    Ok(get_hook_status(state))
}

#[tauri::command]
pub fn get_omp_status(state: tauri::State<AppState>) -> String {
    let status = match omp_addon(&state) {
        Ok(addon) if addon.is_current() => HookStatus::Connected,
        Ok(addon) if addon.is_installed() => HookStatus::StalePath,
        _ => HookStatus::NotSetUp,
    };
    hook_setup::hook_status_str(status).to_string()
}

#[tauri::command]
pub fn setup_omp(state: tauri::State<AppState>) -> Result<String, String> {
    omp_addon(&state)?.install().map_err(|e| e.to_string())?;
    Ok(get_omp_status(state))
}

#[tauri::command]
pub fn remove_omp(state: tauri::State<AppState>) -> Result<String, String> {
    Addon::omp(&home_dir()?, None).remove().map_err(|e| e.to_string())?;
    Ok(get_omp_status(state))
}

#[tauri::command]
pub fn get_codex_hook_status() -> String {
    match hook_exe_path() {
        None => "noHook".to_string(),
        Some(exe) => hook_setup::hook_status_str(
            hook_setup::status_codex(&read_codex_hooks(), &exe.to_string_lossy())
        ).to_string(),
    }
}

#[tauri::command]
pub fn setup_codex_hook() -> Result<String, String> {
    let exe = hook_exe_path().ok_or("Hook binary (mouse-alerts-hook.exe) not found next to the app.")?;
    let exe = exe.to_string_lossy().to_string();
    write_codex_hooks_with(|s| hook_setup::register_codex(s, &exe))?;
    Ok(get_codex_hook_status())
}

#[tauri::command]
pub fn remove_codex_hook() -> Result<String, String> {
    write_codex_hooks_with(hook_setup::remove)?;
    Ok(get_codex_hook_status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_gating() {
        assert!(!should_play_sound(false, false, false)); // disabled
        assert!(should_play_sound(true, false, true));     // enabled, not away-gated
        assert!(!should_play_sound(true, true, true));     // away-only, but at terminal
        assert!(should_play_sound(true, true, false));     // away-only, and away
    }

    #[test]
    fn apply_setting_updates_media_action_keys() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "pause_on_alert", &serde_json::json!(false)));
        assert_eq!(c.pause_on_alert, false);
        assert!(apply_setting(&mut c, "exit_fullscreen_on_alert", &serde_json::json!(true)));
        assert_eq!(c.exit_fullscreen_on_alert, true);
        assert!(apply_setting(&mut c, "game_mode", &serde_json::json!(true)));
        assert_eq!(c.game_mode, true);
    }

    #[test]
    fn apply_setting_updates_answer_from_box() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "answer_from_box", &serde_json::json!(false)));
        assert_eq!(c.answer_from_box, false);
    }

    #[test]
    fn apply_setting_updates_known_keys() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "theme", &serde_json::json!("terminal")));
        assert_eq!(c.theme, "terminal");
        assert!(apply_setting(&mut c, "text_scale", &serde_json::json!(1.25)));
        assert_eq!(c.text_scale, 1.25);
        assert!(apply_setting(&mut c, "reduce_motion", &serde_json::json!(true)));
        assert!(c.reduce_motion);
        assert!(!apply_setting(&mut c, "bogus_key", &serde_json::json!(1)));
    }

    #[test]
    fn apply_setting_handles_polish_keys() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "theme_faithful", &serde_json::json!(true)));
        assert!(c.theme_faithful);
        assert!(apply_setting(&mut c, "sound_volume", &serde_json::json!(0.25)));
        assert_eq!(c.sound_volume, 0.25);
        assert!(apply_setting(&mut c, "sound_chime", &serde_json::json!("marimba")));
        assert_eq!(c.sound_chime, "marimba");
        assert!(!apply_setting(&mut c, "bogus_key", &serde_json::json!(1)));
    }

    #[test]
    fn paused_defers() {
        assert!(should_defer(true));
        assert!(!should_defer(false));
    }

    #[test]
    fn status_label_pluralizes() {
        assert_eq!(status_label(0), "Listening");
        assert_eq!(status_label(1), "1 agent session");
        assert_eq!(status_label(3), "3 agent sessions");
    }

    #[test]
    fn mark_hidden_makes_a_reopen_recent() {
        // After a focus-loss hide, the tray-click reopen guard should consider it recent.
        mark_hidden();
        assert!(hidden_recently());
    }

    #[test]
    fn anchors_bottom_right_with_margin() {
        // work area 0,0..1920,1040 (taskbar ~40px), panel 380x560, margin 12
        let (x, y) = anchor_top_left((0, 0, 1920, 1040), (380, 560), 12);
        assert_eq!(x, 1920 - 380 - 12);
        assert_eq!(y, 1040 - 560 - 12);
    }

    #[test]
    fn clamps_to_work_area_top_left_on_tiny_screens() {
        let (x, y) = anchor_top_left((0, 0, 300, 300), (380, 560), 12);
        assert_eq!(x, 0);
        assert_eq!(y, 0);
    }

    #[test]
    fn get_quick_replies_shape() {
        // The JSON exposes enabled/button/default/rules with snake_case rule fields.
        let cfg = classify::Config::default();
        let v = quick_replies_json(&cfg);
        assert_eq!(v["enabled"], true);
        assert_eq!(v["button"], "mb5");
        assert_eq!(v["default"][0], "sounds good");
        assert!(v["rules"].is_array());
    }

    #[test]
    fn apply_setting_handles_suppress_on_background_tasks() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "suppress_on_background_tasks", &serde_json::json!(false)));
        assert!(!c.suppress_on_background_tasks);
    }

    #[test]
    fn apply_setting_handles_codex_cloud() {
        let mut c = classify::Config::default();
        assert!(!c.codex_cloud_enabled);
        assert!(apply_setting(&mut c, "codex_cloud_enabled", &serde_json::json!(true)));
        assert!(c.codex_cloud_enabled);
    }

    #[test]
    fn quick_replies_json_includes_ai_and_judge() {
        let cfg = classify::Config::default();
        let v = quick_replies_json(&cfg);
        assert_eq!(v["ai"]["enabled"], false);
        assert_eq!(v["ai"]["baseUrl"], "http://localhost:1234/v1");
        assert_eq!(v["ai"]["model"], "");
        assert_eq!(v["judge"]["baseUrl"], "");
    }

    #[test]
    fn apply_setting_handles_enhance_enabled() {
        let mut cfg = classify::Config::default();
        assert!(apply_setting(&mut cfg, "enhance_enabled", &serde_json::json!(true)));
        assert!(cfg.quick_reply.enhance.enabled);
    }

    #[test]
    fn quick_replies_json_includes_enhance() {
        let mut cfg = classify::Config::default();
        cfg.quick_reply.enhance.enabled = true;
        let v = quick_replies_json(&cfg);
        assert_eq!(v["enhance"]["enabled"], serde_json::json!(true));
    }

    #[test]
    fn apply_ai_settings_replaces_both_sections() {
        let mut cfg = classify::Config::default();
        apply_ai_settings(
            &mut cfg,
            classify::AiConfig { enabled: true, base_url: "http://x/v1".into(), model: "m".into(), api_key: "k".into() },
            classify::JudgeConfig { base_url: "http://j/v1".into(), model: "jm".into(), api_key: "jk".into() },
        );
        assert!(cfg.quick_reply.ai.enabled);
        assert_eq!(cfg.quick_reply.ai.model, "m");
        assert_eq!(cfg.quick_reply.judge.base_url, "http://j/v1");
    }

    #[test]
    fn test_connection_label_formats() {
        assert_eq!(
            connection_label(&["a".into(), "b".into()], ""),
            "connected \u{2014} 2 models, using a"
        );
        assert_eq!(
            connection_label(&["a".into()], "pinned"),
            "connected \u{2014} 1 models, using pinned"
        );
    }
}
