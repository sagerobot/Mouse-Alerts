use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, PhysicalPosition};

mod addon;
mod benchmark;
mod boxlog;
mod chat;
mod cloud_watch;
mod dock;
mod enhance;
mod hook_setup;
pub mod host;
mod icons;
mod local_ai;
mod media;
mod mouse_hook;
mod news;
mod omp;
mod palette;
mod peacock;
mod pictures;
mod presenter;
mod roles;
mod settings_window;
mod turn_cache;
mod updater;
mod usage;
mod viewer;
mod welcome;
use presenter::{Pending, TauriPresenter};
use settings_window::AppState;

/// Place `win` relative to the cursor, clamped to stay fully on the monitor under the cursor.
///
/// `anchor` is an optional point in CSS px from the window's top-left (the Approve button's
/// center, measured by the frontend). When given, the box is placed so that point sits under
/// the cursor — one-click approval, and the box grows upward so its bottom can't fall off the
/// screen. When `None` (e.g. the tray "Test box"), it falls back to the old (+12, +12) offset.
///
/// Used by both the tray "Test box" handler and the real presenter so the clamping
/// logic lives in exactly one place.
pub fn position_box_at_cursor(
    app: &tauri::AppHandle,
    win: &tauri::WebviewWindow,
    anchor: Option<(f64, f64)>,
) {
    let cursor = match app.cursor_position() {
        Ok(c) => c,
        Err(e) => {
            // Bailing out here used to leave the box at its STALE last position — which,
            // after a display-sleep topology change, can be coordinates no live monitor
            // covers (the box then "shows" invisibly off-screen). Center on a real monitor
            // instead so the box is always somewhere the user can see.
            boxlog::log(&format!("position: cursor_position failed ({e}) -> centering instead"));
            center_box_on_screen(app, win);
            return;
        }
    };
    let Some(monitor) = monitor_at(app, Some(cursor)) else { return };
    let (w, h) = size_on(win, &monitor);
    // `anchor` is in CSS (logical) px; everything else is physical px.
    let offset = match anchor {
        Some((ax, ay)) => (-ax * monitor.scale_factor(), -ay * monitor.scale_factor()),
        None => (12.0, 12.0),
    };
    let (x, y) = keep_inside((cursor.x + offset.0, cursor.y + offset.1), (w, h), &monitor);
    let _ = win.set_position(PhysicalPosition::new(x as i32, y as i32));
}

/// The monitor containing `point`, else the primary one.
pub(crate) fn monitor_at(app: &tauri::AppHandle, point: Option<PhysicalPosition<f64>>) -> Option<tauri::Monitor> {
    let contains = |m: &tauri::Monitor, c: PhysicalPosition<f64>| {
        let (p, s) = (m.position(), m.size());
        c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64
            && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
    };
    point
        .and_then(|c| app.available_monitors().ok()?.into_iter().find(|m| contains(m, c)))
        .or_else(|| app.primary_monitor().ok().flatten())
}

/// The size `win` will have on `monitor`: Windows resizes it when the two monitors' scales differ,
/// but only once it has moved there.
fn size_on(win: &tauri::WebviewWindow, monitor: &tauri::Monitor) -> (f64, f64) {
    let size = win.outer_size().unwrap_or_else(|_| tauri::PhysicalSize::new(640, 200));
    let resize = monitor.scale_factor() / win.scale_factor().unwrap_or(1.0);
    (size.width as f64 * resize, size.height as f64 * resize)
}

/// Move a window at (`x`, `y`) so that all of it is on `monitor`; its top left, if it can't be.
fn keep_inside((x, y): (f64, f64), (w, h): (f64, f64), monitor: &tauri::Monitor) -> (f64, f64) {
    let (p, s) = (monitor.position().cast::<f64>(), monitor.size().cast::<f64>());
    (x.min(p.x + s.width - w).max(p.x), y.min(p.y + s.height - h).max(p.y))
}

/// Center `win` on the monitor under the cursor (falls back to the primary monitor). Used for
/// the "Test box" preview so it isn't hidden behind the tray/settings panel near the cursor.
pub fn center_box_on_screen(app: &tauri::AppHandle, win: &tauri::WebviewWindow) {
    let Some(monitor) = monitor_at(app, app.cursor_position().ok()) else { return };
    let (w, h) = size_on(win, &monitor);
    let (p, s) = (monitor.position().cast::<f64>(), monitor.size().cast::<f64>());
    let _ = win.set_position(PhysicalPosition::new((p.x + (s.width - w) / 2.0) as i32, (p.y + (s.height - h) / 2.0) as i32));
}

/// Post-show sanity check for the alert box: if the window ended up with no meaningful
/// overlap with any live monitor (e.g. a stale position pointing at a monitor that detached
/// while the displays slept), pull it to the center of a real monitor instead of leaving it
/// invisibly off-screen. Logs the outcome either way, so `box.log` records every show.
pub(crate) fn verify_box_on_screen(app: &tauri::AppHandle, win: &tauri::WebviewWindow) {
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        boxlog::log("show: could not read box geometry after show");
        return;
    };
    let rect = foreground::Rect {
        left: pos.x,
        top: pos.y,
        right: pos.x + size.width as i32,
        bottom: pos.y + size.height as i32,
    };
    let monitors: Vec<foreground::Rect> = app
        .available_monitors()
        .map(|ms| {
            ms.iter()
                .map(|m| {
                    let p = m.position();
                    let s = m.size();
                    foreground::Rect {
                        left: p.x,
                        top: p.y,
                        right: p.x + s.width as i32,
                        bottom: p.y + s.height as i32,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    if foreground::rect_on_any_monitor(rect, &monitors) {
        boxlog::log(&format!(
            "show: box at ({},{}) {}x{}, visible={}, {} monitors",
            pos.x, pos.y, size.width, size.height,
            win.is_visible().unwrap_or(false), monitors.len()
        ));
    } else {
        boxlog::log(&format!(
            "show: box at ({},{}) overlaps NO live monitor ({} known) -> recentering",
            pos.x, pos.y, monitors.len()
        ));
        center_box_on_screen(app, win);
    }
}

/// Tray "Reset alert windows" handler: destroy and recreate the box + palette + enhance
/// windows from their original config, then re-run the launch warm-up so their webviews are
/// initialized and listening before the next alert. Recovers from any wedged window/WebView2
/// state (e.g. a renderer whose composition surface died across a display-sleep cycle)
/// without restarting the daemon. Any alert pending in the old box resolves as Ask (defer to
/// the terminal).
pub(crate) fn reset_alert_windows(app: &tauri::AppHandle) {
    boxlog::log("reset: rebuilding box + palette + enhance windows");
    app.state::<Pending>().defer_current();
    app.state::<Pending>().page_gone();
    palette::dismiss(app); // clears the visible flag + captured target for the old window
    // Kill any in-flight clarifier session/undo — both point at the window being destroyed
    // (the generation-id gate then silences that session's still-running background task).
    {
        let st = app.state::<AppState>();
        *st.enhance.lock().unwrap() = None;
        *st.enhance_undo.lock().unwrap() = None;
    }
    let app = app.clone();
    if let Some(win) = app.get_webview_window(viewer::LABEL) {
        let _ = win.destroy(); // made again when next needed
    }
    std::thread::spawn(move || {
        for label in ["box", "palette", "enhance"] {
            rebuild_window(&app, label);
        }
    });
}

/// Destroy window `label` and create it again from its original config. MUST run off the main
/// thread: the old label is only released once the main event loop has processed the destroy, so
/// waiting for it there would wait forever (and the rebuild fail with "already exists").
pub(crate) fn rebuild_window(app: &tauri::AppHandle, label: &str) -> bool {
    use std::time::{Duration, Instant};
    let Some(wcfg) = app.config().app.windows.iter().find(|w| w.label == label).cloned() else {
        return false;
    };
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.destroy();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.get_webview_window(label).is_some() {
        if Instant::now() > deadline {
            boxlog::log(&format!("rebuild: '{label}' was not released after 5s"));
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    match tauri::WebviewWindowBuilder::from_config(app, &wcfg).and_then(|b| b.build()) {
        Ok(win) => {
            // Same warm-up as launch: initialize the webview far off-screen; the page
            // hides itself via warm_done / palette_warm_done once its listeners are live.
            let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
            let _ = win.show();
            boxlog::log(&format!("rebuild: '{label}' recreated"));
            true
        }
        Err(e) => {
            boxlog::log(&format!("rebuild: '{label}' failed: {e}"));
            false
        }
    }
}

/// Tray "Test box" handler: emit a representative `ma://show` payload so the box renders a
/// real alert (the frontend sizes it and calls `box_ready`, which centers the preview).
/// Cycles through one sample per click so every variant — git, danger, edit, question,
/// notification — can be previewed. (Previously this just showed an empty box window.)
pub(crate) fn show_test_box(app: &tauri::AppHandle) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if app.state::<Pending>().is_busy() {
        return; // never paint a sample over a real request
    }
    static IDX: AtomicUsize = AtomicUsize::new(0);
    // Preview boxes go to screen center (the cursor is usually on the tray/panel, which
    // would otherwise cover the box).
    settings_window::request_centered_box();
    let samples = [
        serde_json::json!({ "kind":"approval","project":"Mouse-Alerts","tool":"Bash",
            "summary":"Push to origin/main","detail":"git push origin main",
            "dangerous":false,"reasons":[],"category":"git","peacockColor":"#2aa889" }),
        serde_json::json!({ "kind":"approval","project":"infra-terraform","tool":"Bash",
            "summary":"Remove build folder","detail":"rm -rf build",
            "dangerous":true,"reasons":["Destructive file operation"],"category":"run","peacockColor":"#e08a3c" }),
        serde_json::json!({ "kind":"approval","project":"api","tool":"Write",
            "summary":"","detail":"C:/proj/src/auth.rs",
            "dangerous":false,"reasons":[],"category":"edit","peacockColor":serde_json::Value::Null }),
        serde_json::json!({ "kind":"question","project":"my-portfolio-site","tool":"AskUserQuestion",
            "summary":"","detail":"The site needs somewhere to keep its comments.","answerable":true,
            "questions":[
                { "question":"Which database?", "multi_select":false, "selected":[0], "value":"", "options":[
                    { "label":"SQLite", "description":"One file, nothing to run" },
                    { "label":"Postgres", "description":"Its own server" }] },
                { "question":"What should comments support?", "multi_select":true, "selected":[], "value":"", "options":[
                    { "label":"Replies", "description":"" }, { "label":"Images", "description":"" }] }],
            "dangerous":false,"reasons":[],"category":"ask","peacockColor":"#d4a72c" }),
        serde_json::json!({ "kind":"notification","project":"dotfiles","tool":"",
            "summary":"Claude is waiting for you","detail":"",
            "dangerous":false,"reasons":[],"category":"wait","peacockColor":"#8b5cf6",
            "canReply":true,"quickReplies":["sounds good","approved"],
            "message":"The new shell prompt is in place and the **tests pass**.\n\n- Colors match your theme\n- `git` status shows on the right\n\nShall I remove the old one?" }),
    ];
    let i = IDX.fetch_add(1, Ordering::Relaxed) % samples.len();
    let mut sample = samples[i].clone();
    sample["id"] = presenter::TEST_BOX_ID.into();
    if let Some(win) = app.get_webview_window("box") {
        let _ = win.emit("ma://show", sample);
    }
}

/// Build the tray menu from `updater::tray_labels`, so the "Install update" item is added
/// exactly when an update is available. Used for both the initial menu and later rebuilds.
fn build_tray_menu(
    app: &tauri::AppHandle,
    update: Option<&updater::UpdateInfo>,
) -> tauri::Result<Menu<tauri::Wry>> {
    // Checked state read at build time; every game_mode change rebuilds the menu.
    let game_mode = app.state::<AppState>().config.lock().unwrap().game_mode;
    let mut items: Vec<Box<dyn tauri::menu::IsMenuItem<tauri::Wry>>> = Vec::new();
    for (id, label) in updater::tray_labels(update) {
        if id == "game_mode" {
            items.push(Box::new(CheckMenuItem::with_id(app, id, label, true, game_mode, None::<&str>)?));
        } else {
            items.push(Box::new(MenuItem::with_id(app, id, label, true, None::<&str>)?));
        }
    }
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = items.iter().map(|i| i.as_ref()).collect();
    Menu::with_items(app, &refs)
}

/// Rebuild the tray menu to reflect the current update and game-mode state (no-op if the
/// tray isn't stored yet).
pub(crate) fn refresh_tray(app: &tauri::AppHandle, update: Option<&updater::UpdateInfo>) {
    if let Ok(menu) = build_tray_menu(app, update) {
        let state = app.state::<AppState>();
        let guard = state.tray.lock().unwrap();
        if let Some(tray) = guard.as_ref() {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

/// Load config from `%APPDATA%\mouse-alerts\config.toml` (Windows) / OS equivalent.
/// Falls back to compiled-in defaults if the file is absent or unparseable.
fn load_config() -> classify::Config {
    if let Some(dir) = dirs::config_dir() {
        let path = dir.join("mouse-alerts").join("config.toml");
        if let Ok(s) = std::fs::read_to_string(&path) {
            match classify::Config::from_toml(&s) {
                Ok(c) => return c,
                // The next settings change writes the whole file, so keep the user's version.
                Err(e) => {
                    boxlog::log(&format!("config: unreadable, kept as config.toml.bad: {e}"));
                    let _ = std::fs::copy(&path, dir.join("mouse-alerts").join("config.toml.bad"));
                }
            }
        }
    }
    classify::Config::default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Loaded before the builder chain so `AppState` can be `manage()`d before any webview
    // exists — a webview's IPC can race `setup()` and call in before it gets there, and
    // `state::<AppState>()` panics if the state isn't managed yet (see the `ai` window,
    // whose `ai-window.ts` module init calls `get_quick_replies` on load). This is proof
    // that a *hidden* window's webview can initialize and run page JS well before it's
    // ever shown — see the box/palette warm-up comment in `setup()` below, which relies on
    // this same async-init behavior instead of the (incorrect) old assumption that hidden
    // webviews don't run JS at all.
    let cfg = load_config();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None::<Vec<&str>>,
        ));

    #[cfg(feature = "updater")]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    builder
        .manage(Pending::default())
        .manage(viewer::Viewer::default())
        .manage(dock::Dock::default())
        .manage(chat::Chats::default())
        .manage(news::News::default())
        .manage(omp::Omps::default())
        .manage(icons::Icons::default())
        .manage(usage::Usage::default())
        .manage(settings_window::AppState {
            config: std::sync::Mutex::new(cfg.clone()),
            paused: std::sync::atomic::AtomicBool::new(false),
            ai_answers: std::sync::atomic::AtomicBool::new(false),
            engage_hwnd: std::sync::Mutex::new(None),
            auto_paused: std::sync::atomic::AtomicBool::new(false),
            stay_paused_on_hide: std::sync::atomic::AtomicBool::new(false),
            turns: std::sync::Mutex::new(turn_cache::TurnStore::default()),
            palette_project: std::sync::Mutex::new(None),
            reply_hwnd: std::sync::Mutex::new(None),
            update: std::sync::Mutex::new(None),
            update_checked: std::sync::atomic::AtomicBool::new(false),
            tray: std::sync::Mutex::new(None),
            bench_abort: std::sync::Mutex::new(None),
            enhance: std::sync::Mutex::new(None),
            enhance_undo: std::sync::Mutex::new(None),
            codex_cloud_status: std::sync::Mutex::new("disabled".into()),
        })
        .invoke_handler(tauri::generate_handler![
            presenter::submit_decision,
            presenter::submit_reply,
            presenter::set_drafting,
            presenter::box_ready,
            presenter::box_grow,
            presenter::open_link,
            presenter::drag_box,
            presenter::load_picture,
            pictures::save_picture,
            dock::dock_state,
            dock::dock_fit,
            dock::dock_drag,
            dock::dock_drop,
            dock::shift_held,
            dock::dock_open,
            dock::dock_type,
            dock::dock_terminal,
            dock::dock_clicks,
            dock::chat_answer,
            dock::dock_out,
            dock::dock_hide,
            dock::session_end,
            omp::omp_live,
            omp::omp_do,
            omp::omp_start,
            roles::start_choices,
            roles::save_role,
            roles::delete_role,
            roles::start_agent,
            omp::open_in_terminal,
            omp::past_chats,
            omp::pick_folder,
            icons::agent_icon,
            icons::folder_icon,
            icons::set_agent_icon,
            icons::save_icon,
            usage::usage,
            chat::chat_home,
            chat::chat_step,
            news::dock_read,
            news::chat_seen,
            chat::glimpse,
            chat::chat_session,
            chat::chat_pop,
            chat::chat_tuck,
            chat::chat_resize,
            chat::chat_resized,
            chat::chat_read,
            chat::chat_picture,
            chat::chat_view_picture,
            media::now_playing,
            media::media_art,
            media::play_or_pause,
            chat::chat_write,
            viewer::view_picture,
            viewer::viewer_opening,
            viewer::viewer_picture,
            viewer::viewer_closed,
            viewer::viewer_ready,
            presenter::warm_done,
            presenter::engage_alert,
            presenter::submit_answers,
            presenter::toggle_media,
            settings_window::get_theme,
            settings_window::get_settings,
            settings_window::set_setting,
            settings_window::set_paused,
            settings_window::get_codex_cloud_status,
            settings_window::set_launch_at_login,
            settings_window::open_config,
            settings_window::trigger_test,
            settings_window::quit_app,
            settings_window::get_quick_replies,
            settings_window::set_quick_replies,
            settings_window::set_ai_settings,
            settings_window::ai_list_models,
            settings_window::ai_test_connection,
            settings_window::probe_local_ai,
            settings_window::start_local_ai,
            settings_window::get_hook_status,
            settings_window::setup_hook,
            settings_window::remove_hook,
            settings_window::get_omp_status,
            settings_window::setup_omp,
            settings_window::remove_omp,
            settings_window::get_codex_hook_status,
            settings_window::setup_codex_hook,
            settings_window::remove_codex_hook,
            settings_window::show_ai_window,
            welcome::show_welcome,
            welcome::welcome_ready,
            welcome::close_welcome,
            palette::palette_ready,
            palette::pick_reply,
            palette::palette_dismiss,
            palette::palette_warm_done,
            palette::trigger_palette,
            palette::palette_grow,
            updater::get_update_status,
            updater::check_for_update,
            updater::install_update,
            updater::restart_app,
            benchmark::run_benchmark,
            benchmark::stop_benchmark,
            benchmark::get_benchmark_results,
            benchmark::open_benchmark_file,
            benchmark::judge_results,
            enhance::enhance_start,
            enhance::enhance_ready,
            enhance::enhance_finish,
            enhance::enhance_cancel,
            enhance::enhance_undo_apply,
            enhance::enhance_warm_done,
        ])
        .setup(move |app| {
            settings_window::refresh_addons(&app.state::<settings_window::AppState>());
            pictures::clean_up();

            // Register the daemon to launch at login.
            use tauri_plugin_autostart::ManagerExt;
            if let Err(e) = app.autolaunch().enable() {
                eprintln!("mouse-alerts: autostart registration failed: {e}");
            }

            let menu = build_tray_menu(app.handle(), None)?;

            let tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Mouse Alerts")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, button_state: tauri::tray::MouseButtonState::Up, .. } = event {
                        chat::toggle_settings(tray.app_handle());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "test" => show_test_box(app),
                    "test_palette" => palette::trigger_palette(app.clone()),
                    "reset_box" => reset_alert_windows(app),
                    "ai" => settings_window::show_ai_window(app.clone()),
                    "update" => {
                        chat::show_settings(app);
                        let _ = app.emit("ma://focus-updates", ());
                    }
                    "game_mode" => {
                        let on = {
                            let state = app.state::<AppState>();
                            let mut cfg = state.config.lock().unwrap();
                            cfg.game_mode = !cfg.game_mode;
                            settings_window::persist(&cfg);
                            cfg.game_mode
                        };
                        let update = app.state::<AppState>().update.lock().unwrap().clone();
                        refresh_tray(app, update.as_ref());
                        // Panel webview persists across shows — tell it to re-read settings.
                        let _ = app.emit("ma://settings-changed", on);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            // Warm up the box window's WebView2 at launch. WebView2 initialization is
            // ASYNCHRONOUS and its timing isn't guaranteed relative to the rest of setup() —
            // for the box/palette specifically, the risk is that the `ma://show` event
            // listener registered by the page's JS may not be wired up yet when the first
            // emit fires (a hidden window's webview CAN start running page JS well before
            // it's ever shown — see the `ai` window, whose module-level JS raced `setup()`
            // and `manage()` itself, per the `AppState` comment above). Without this warm-up,
            // the FIRST box after launch can be lost: present() emits `ma://show` before the
            // listener exists, so the box never appears and the hook blocks until its
            // timeout. We show the window far off-screen to force early initialization; the
            // frontend calls `warm_done` once its listener is registered, which hides it
            // again.
            if let Some(win) = app.get_webview_window("box") {
                let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
                let _ = win.show();
            }

            // Warm up the palette window's WebView2 (same reason as the box: webview init is
            // asynchronous, so its event listeners may not be registered when the first emit
            // fires). palette.ts calls palette_warm_done once ready, which hides it again.
            if let Some(win) = app.get_webview_window("palette") {
                let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
                let _ = win.show();
            }

            // Warm up the enhance window's WebView2 (same reason as box/palette).
            if let Some(win) = app.get_webview_window("enhance") {
                let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
                let _ = win.show();
            }

            // The AI window is a normal decorated window; its close button must HIDE it
            // (the daemon lives in the tray — destroying the window would break reopen).
            if let Some(ai) = app.get_webview_window("ai") {
                let a = ai.clone();
                ai.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = a.hide();
                    }
                });
            }

            tauri::async_runtime::spawn(dock::run(app.handle().clone()));
            tauri::async_runtime::spawn(news::run(app.handle().clone()));
            tauri::async_runtime::spawn(omp::run(app.handle().clone()));

            // Spawn the named-pipe server.  It runs forever (`-> !`) in a background task.
            let handle = app.handle().clone();
            // Enable/disable autostart to match the persisted setting.
            // (autolaunch already enabled above; if cfg.launch_at_login is false, disable it.)
            if !cfg.launch_at_login {
                use tauri_plugin_autostart::ManagerExt;
                let _ = app.autolaunch().disable();
            }
            // `AppState` is already managed (pre-builder, so webview IPC can never race it);
            // just stash the tray icon now that it exists.
            *app.state::<AppState>().tray.lock().unwrap() = Some(tray);
            welcome::greet(app.handle());

            #[cfg(feature = "updater")]
            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    updater::run_check_and_store(&h).await;
                });
            }

            mouse_hook::install(
                app.handle().clone(),
                cfg.quick_reply.enabled,
                foreground::trigger_button_code(&cfg.quick_reply.button),
            );
            let presenter = Arc::new(TauriPresenter { app: handle });
            let cloud_presenter = presenter.clone();
            let cloud_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                cloud_watch::run(cloud_app, cloud_presenter).await;
            });
            let config_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let app = config_app.clone();
                    let live_config =
                        move || app.state::<AppState>().config.lock().unwrap().clone();
                    let presenter = presenter.clone();
                    let task = tauri::async_runtime::spawn(async move {
                        server::run(live_config, presenter).await;
                    });
                    if let Err(e) = task.await {
                        eprintln!("mouse-alerts: server task panicked, restarting: {e}");
                    }
                    // server::run returns `!`; the join only resolves on panic → restart.
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
