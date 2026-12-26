//! The settings: what the panel in the chat window (`settings.ts`) reads and changes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use serde_json::{json, Value};
use tauri::{Emitter, Manager};
use crate::addon::{Addon, CHOICES_RULE};
use crate::hook_setup::{self, HookStatus};

/// Live, app-wide settings. `config` mirrors the persisted Config (the panel-editable subset
/// is what matters here); `paused` is runtime-only (no alerts until the user wants them again, or a restart).
pub struct AppState {
    pub config: Mutex<classify::Config>,
    pub paused: AtomicBool,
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
    /// Latest update found by a check (display info only). None = up to date / not yet checked.
    pub update: Mutex<Option<crate::updater::UpdateInfo>>,
    /// Whether an update check has completed at least once this run.
    pub update_checked: AtomicBool,
    /// The tray icon handle, so its menu can be rebuilt when an update appears.
    #[cfg_attr(not(feature = "updater"), allow(dead_code))]
    pub tray: Mutex<Option<tauri::tray::TrayIcon>>,
    /// Human-readable state of the optional Codex Cloud polling adapter.
    pub codex_cloud_status: Mutex<String>,
}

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

/// Apply one key/value to the config; returns false for unknown keys.
pub fn apply_setting(cfg: &mut classify::Config, key: &str, value: &Value) -> bool {
    match key {
        "theme"               => { if let Some(s) = value.as_str()  { cfg.theme = s.to_string(); } }
        "suppress_in_vscode"  => { if let Some(b) = value.as_bool() { cfg.suppress_in_vscode = b; } }
        "reduce_motion"       => { if let Some(b) = value.as_bool() { cfg.reduce_motion = b; } }
        "text_scale"          => { if let Some(n) = value.as_f64()  { cfg.text_scale = n; } }
        "bubble_scale"        => { if let Some(n) = value.as_f64()  { cfg.bubble_scale = n; } }
        "button_scale"        => { if let Some(n) = value.as_f64()  { cfg.button_scale = n; } }
        "voice"               => { if let Some(b) = value.as_bool() { cfg.voice = b; } }
        "voice_name"          => { if let Some(s) = value.as_str()  { cfg.voice_name = s.to_string(); } }
        "voice_speed"         => { if let Some(n) = value.as_f64()  { cfg.voice_speed = n; } }
        "sound_enabled"       => { if let Some(b) = value.as_bool() { cfg.sound_enabled = b; } }
        "sound_only_when_away"=> { if let Some(b) = value.as_bool() { cfg.sound_only_when_away = b; } }
        "pause_on_alert"          => { if let Some(b) = value.as_bool() { cfg.pause_on_alert = b; } }
        "exit_fullscreen_on_alert"=> { if let Some(b) = value.as_bool() { cfg.exit_fullscreen_on_alert = b; } }
        "game_mode"               => { if let Some(b) = value.as_bool() { cfg.game_mode = b; } }
        "quiet_hours"             => { if let Some(b) = value.as_bool() { cfg.quiet_hours = b; } }
        "quiet_from"              => { if let Some(s) = value.as_str().filter(|s| !s.is_empty()) { cfg.quiet_from = s.to_string(); } }
        "quiet_to"                => { if let Some(s) = value.as_str().filter(|s| !s.is_empty()) { cfg.quiet_to = s.to_string(); } }
        "quiet_presenting"        => { if let Some(b) = value.as_bool() { cfg.quiet_presenting = b; } }
        "close_when_left"         => { if let Some(b) = value.as_bool() { cfg.close_when_left = b; } }
        "keep_spotify_playing"    => { if let Some(b) = value.as_bool() { cfg.keep_spotify_playing = b; } }
        "answer_from_box"         => { if let Some(b) = value.as_bool() { cfg.answer_from_box = b; } }
        "alert_shortcut"          => { if let Some(s) = value.as_str()  { cfg.alert_shortcut = s.to_string(); } }
        "dock"                    => { if let Some(b) = value.as_bool() { cfg.dock = b; } }
        "dock_unfolded"           => { if let Some(b) = value.as_bool() { cfg.dock_unfolded = b; } }
        "bubble_names"            => { if let Some(b) = value.as_bool() { cfg.bubble_names = b; } }
        "own_faces"               => { if let Ok(f) = serde_json::from_value(value.clone()) { cfg.own_faces = f; } }
        "dock_messages"           => { if let Some(b) = value.as_bool() { cfg.dock_messages = b; } }
        "pc_agent"                => { if let Some(b) = value.as_bool() { cfg.pc_agent = b; } }
        "dock_halves"             => { if let Ok(h) = serde_json::from_value(value.clone()) { cfg.dock_halves = h; } }
        "half_first"              => { if let Ok(h) = serde_json::from_value(value.clone()) { cfg.half_first = h; } }
        "half_second"             => { if let Ok(h) = serde_json::from_value(value.clone()) { cfg.half_second = h; } }
        "curve_style" => { if let Ok(s) = serde_json::from_value(value.clone()) { cfg.curves.style = s; } }
        "curve_shape" => { if let Ok(s) = serde_json::from_value(value.clone()) { cfg.curves.shape = s; } }
        "curve_size"  => { if let Some(n) = value.as_f64() { cfg.curves.size = n; } }
        "curve_pull"  => { if let Some(n) = value.as_f64() { cfg.curves.pull = n; } }
        "turns"            => { if let Some(b) = value.as_bool() { cfg.turns.on = b; } }
        "light_on_battery" => { if let Some(b) = value.as_bool() { cfg.turns.light_on_battery = b; } }
        "most_jobs"        => { if let Some(n) = value.as_str().and_then(|s| s.parse().ok()) { cfg.turns.most_jobs = n; } }
        "most_games"       => { if let Some(n) = value.as_str().and_then(|s| s.parse().ok()) { cfg.turns.most_games = n; } }
        "tell_odd"         => { if let Some(b) = value.as_bool() { cfg.turns.tell_odd = b; } }
        "safety"           => { if let Some(b) = value.as_bool() { cfg.turns.safety = b; } }
        "agent_choices"           => { if let Some(b) = value.as_bool() { cfg.agent_choices = b; } }
        "suppress_on_background_tasks" => { if let Some(b) = value.as_bool() { cfg.suppress_on_background_tasks = b; } }
        "subagent_alerts" => { if let Some(b) = value.as_bool() { cfg.subagent_alerts = b; } }
        "codex_cloud_enabled" => { if let Some(b) = value.as_bool() { cfg.codex_cloud_enabled = b; } }
        "theme_faithful" => { if let Some(b) = value.as_bool() { cfg.theme_faithful = b; } }
        "sound_volume"   => { if let Some(n) = value.as_f64()  { cfg.sound_volume = n; } }
        "sound_chime"    => { if let Some(s) = value.as_str()  { cfg.sound_chime = s.to_string(); } }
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
            let _ = crate::store::replace(&dir.join("config.toml"), s);
        }
    }
}

#[tauri::command]
pub fn get_settings(app: tauri::AppHandle, state: tauri::State<AppState>) -> Value {
    let why = crate::quiet::why(&app);
    let cfg = state.config.lock().unwrap();
    json!({
        "theme": cfg.theme,
        "suppressInVscode": cfg.suppress_in_vscode,
        "reduceMotion": cfg.reduce_motion,
        "textScale": cfg.text_scale,
        "bubbleScale": cfg.bubble_scale,
        "buttonScale": cfg.button_scale,
        "voice": cfg.voice,
        "voiceName": cfg.voice_name,
        "voiceSpeed": cfg.voice_speed,
        "soundEnabled": cfg.sound_enabled,
        "soundOnlyWhenAway": cfg.sound_only_when_away,
        "launchAtLogin": cfg.launch_at_login,
        "pauseOnAlert": cfg.pause_on_alert,
        "exitFullscreenOnAlert": cfg.exit_fullscreen_on_alert,
        "gameMode": cfg.game_mode,
        "mutedUntil": cfg.muted_until,
        "quietHours": cfg.quiet_hours,
        "quietFrom": cfg.quiet_from,
        "quietTo": cfg.quiet_to,
        "quietPresenting": cfg.quiet_presenting,
        "isMuted": why == Some(crate::quiet::Why::Muted),
        "isQuietHour": why == Some(crate::quiet::Why::Hours),
        "closeWhenLeft": cfg.close_when_left,
        "keepSpotifyPlaying": cfg.keep_spotify_playing,
        "answerFromBox": cfg.answer_from_box,
        "alertShortcut": cfg.alert_shortcut,
        "dock": cfg.dock,
        "dockMessages": cfg.dock_messages,
        "dockUnfolded": cfg.dock_unfolded,
        "ownFaces": cfg.own_faces,
        "bubbleNames": cfg.bubble_names,
        "pcAgent": cfg.pc_agent,
        "dockHalves": cfg.dock_halves,
        "halfFirst": cfg.half_first,
        "halfSecond": cfg.half_second,
        "curveStyle": cfg.curves.style,
        "curveShape": cfg.curves.shape,
        "curveSize": cfg.curves.size,
        "curvePull": cfg.curves.pull,
        "agentChoices": cfg.agent_choices,
        "turns": cfg.turns.on,
        "lightOnBattery": cfg.turns.light_on_battery,
        "mostJobs": cfg.turns.most_jobs.to_string(), // as the lists in the panel have them
        "mostGames": cfg.turns.most_games.to_string(),
        "tellOdd": cfg.turns.tell_odd,
        "safety": cfg.turns.safety,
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
        "default": qr.default,
        "rules": qr.rule,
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
    default: Vec<String>,
    rules: Vec<classify::QuickReplyRule>,
) {
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.quick_reply.enabled = enabled;
        cfg.quick_reply.default = default;
        cfg.quick_reply.rule = rules;
        persist(&cfg);
    }
    refresh_addons(&state);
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
    if matches!(key.as_str(), "dock" | "dock_unfolded" | "own_faces" | "bubble_names" | "pc_agent" | "dock_halves" | "half_first" | "half_second" | "theme" | "text_scale" | "bubble_scale" | "button_scale" | "voice" | "reduce_motion") || key.starts_with("curve_") {
        crate::dock::settings_changed(&app);
    }
    if key == "agent_choices" || key == "turns" {
        refresh_addons(&state);
    }
    // A panel game-mode flip must be mirrored by the tray menu's checkmark.
    if key == "game_mode" {
        let update = state.update.lock().unwrap().clone();
        crate::refresh_tray(&app, update.as_ref());
    }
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
pub fn hook_exe_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sib = exe.parent()?.join("mouse-alerts-hook.exe");
    if sib.exists() { Some(sib) } else { None }
}

fn home_dir() -> Result<std::path::PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "Could not locate your home folder".to_string())
}

/// The same, for an agent that doesn't get it from an add-on.
pub fn rule_for_agents(app: &tauri::AppHandle) -> String {
    agent_rule(&app.state::<AppState>().config.lock().unwrap()).unwrap_or_default()
}

/// What to tell agents, going by the settings: nothing of choices if the box wouldn't show the buttons.
fn agent_rule(cfg: &classify::Config) -> Option<String> {
    let choices = (cfg.agent_choices && cfg.quick_reply.enabled).then(|| CHOICES_RULE.to_string());
    let all: Vec<String> = choices.into_iter().chain(crate::drawer::rule().filter(|_| cfg.dock)).collect();
    (!all.is_empty()).then(|| all.join("\n\n"))
}

fn omp_addon(state: &AppState) -> Result<Addon, String> {
    let cfg = state.config.lock().unwrap();
    Ok(Addon::omp(&home_dir()?, agent_rule(&cfg).as_deref(), crate::jobs::rule(&cfg)))
}

pub fn has_omp_addon(app: &tauri::AppHandle) -> bool {
    omp_addon(&app.state::<AppState>()).is_ok_and(|addon| addon.is_installed())
}

fn claude_addon(state: &AppState, hook_exe: &str) -> Result<Addon, String> {
    Ok(Addon::claude(&home_dir()?, hook_exe, agent_rule(&state.config.lock().unwrap()).as_deref()))
}

/// Bring the installed agent add-ons up to date with this version of the app and the settings.
pub fn refresh_addons(state: &AppState) {
    if let Ok(addon) = omp_addon(state) {
        addon.refresh();
    }
    if let Some(Ok(addon)) = hook_exe_path().map(|exe| claude_addon(state, &exe.to_string_lossy())) {
        addon.refresh();
    }
    refresh_hooks();
}

/// Hooks that an earlier version connected get what this one needs. Codex asks the user to trust those that are new.
fn refresh_hooks() {
    let Some(exe) = hook_exe_path().map(|p| p.to_string_lossy().into_owned()) else { return };
    let mut claude = read_claude_settings();
    if hook_setup::status(&claude, &exe) == HookStatus::Connected && !hook_setup::register(&mut claude, &exe) {
        let _ = write_claude_settings_with(|s| { hook_setup::register(s, &exe); });
    }
    if hook_setup::status(&claude, &exe) == HookStatus::Connected && !hook_setup::register_newer(&mut claude, &exe) && takes_newer_hooks() {
        let _ = write_claude_settings_with(|s| { hook_setup::register_newer(s, &exe); });
    }
    let mut codex = read_codex_hooks();
    if hook_setup::status_codex(&codex, &exe) == HookStatus::Connected && !hook_setup::register_codex(&mut codex, &exe) {
        let _ = write_codex_hooks_with(|s| { hook_setup::register_codex(s, &exe); });
    }
}

/// Whether the user's Claude Code goes on with its settings when they have a hook it doesn't know.
fn takes_newer_hooks() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let said = crate::omp::claude().and_then(|exe| crate::omp::command(exe).arg("--version").creation_flags(CREATE_NO_WINDOW).output().ok());
    said.and_then(|s| hook_setup::version_of(&String::from_utf8_lossy(&s.stdout))).is_some_and(|v| v >= hook_setup::TAKES_UNKNOWN_HOOKS)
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
    let newer = takes_newer_hooks();
    write_claude_settings_with(|s| {
        hook_setup::register(s, &exe);
        if newer {
            hook_setup::register_newer(s, &exe);
        }
    })?;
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
    Addon::omp(&home_dir()?, None, None).remove().map_err(|e| e.to_string())?;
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
    write_codex_hooks_with(|s| { hook_setup::register_codex(s, &exe); })?;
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
    fn get_quick_replies_shape() {
        // The JSON exposes enabled/button/default/rules with snake_case rule fields.
        let cfg = classify::Config::default();
        let v = quick_replies_json(&cfg);
        assert_eq!(v["enabled"], true);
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

}
