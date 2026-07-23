use classify::{Classification, category};
use protocol::{Decision, Request, RequestKind};
use serde_json::json;
use server::Presenter;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{oneshot, Semaphore};

/// Serializes box presentations (one box at a time; concurrent requests queue on `sem`)
/// and holds the oneshot sender that `submit_decision` fires.
pub struct Pending {
    pub slot: Mutex<Option<oneshot::Sender<Decision>>>,
    pub sem: Arc<Semaphore>,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            slot: Mutex::new(None),
            sem: Arc::new(Semaphore::new(1)),
        }
    }
}

pub struct TauriPresenter {
    pub app: AppHandle,
}

/// Spawn background AI suggestion generation for `project`'s turn `turn`; the result lands
/// via `palette::ai_ready` (dropped there if the turn was superseded). No-op when AI is
/// disabled, game mode is on (GPU belongs to the game), or there's no conversation context.
/// Called from `observe` on every Stop and from the palette's MB5 retry for a turn whose
/// generation failed. Spawns on the app runtime's tokio handle — safe from non-tokio
/// threads (the mouse-hook path) — which, unlike tauri's spawn wrapper, exposes an
/// AbortHandle for `record_turn` to cancel a superseded generation.
pub fn spawn_suggestion_generation(
    app: &AppHandle,
    project: String,
    turn: u64,
    last_message: &str,
    exchanges: Vec<protocol::RecentMessage>,
) {
    if exchanges.is_empty() {
        return;
    }
    let st = app.state::<crate::settings_window::AppState>();
    let (ai_cfg, game_mode, rule_replies) = {
        let cfg = st.config.lock().unwrap();
        (
            cfg.quick_reply.ai.clone(),
            cfg.game_mode,
            classify::resolve_quick_replies(last_message, &cfg.quick_reply),
        )
    };
    if !ai_cfg.enabled || game_mode {
        return;
    }
    let ep = suggest::Endpoint {
        base_url: ai_cfg.base_url, model: ai_cfg.model, api_key: ai_cfg.api_key,
    };
    let app2 = app.clone();
    let project2 = project.clone();
    let task = tauri::async_runtime::handle().inner().spawn(async move {
        match suggest::generate(&ep, &exchanges, &rule_replies).await {
            Ok(gen) => {
                let summary = gen.summary.clone();
                // ai_ready stores the result (false = superseded by a newer turn) — only a
                // stored summary may reach the box, same staleness rule as the palette.
                if crate::palette::ai_ready(&app2, &project2, turn, gen.replies, gen.summary) {
                    if let Some(s) = summary {
                        alert_summary_ready(&app2, &project2, turn, s);
                    }
                }
            }
            Err(e) => eprintln!("mouse-alerts: AI suggestions failed: {e}"),
        }
    });
    st.turns.lock().unwrap().set_abort(&project, turn, task.abort_handle());
}

/// A generation with a summary finished and was stored: push it at the box window. Emitted
/// unconditionally — the frontend applies it only when the visible box is a Notification for
/// this exact project+turn (`summaryEventMatches`), so a stale or mistargeted event no-ops.
fn alert_summary_ready(app: &AppHandle, project: &str, turn: u64, summary: String) {
    let payload = serde_json::json!({ "project": project, "turn": turn, "summary": summary });
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("box") {
            let _ = win.emit("ma://alert-summary", payload);
        }
    });
}

impl Presenter for TauriPresenter {
    fn observe(&self, req: &Request) {
        // Only Stop notifications carry conversation context.
        if req.last_message.is_empty() && req.recent_messages.is_empty() {
            return;
        }
        let st = self.app.state::<crate::settings_window::AppState>();
        let turn = st.turns.lock().unwrap().record_turn(
            &req.project, req.last_message.clone(), req.recent_messages.clone());

        // A new turn means the enhanced draft was submitted (or abandoned) — the undo no
        // longer maps onto what's in the input box.
        *self.app.state::<crate::settings_window::AppState>().enhance_undo.lock().unwrap() = None;

        // Background suggestion generation — never on the alert path's critical line.
        spawn_suggestion_generation(
            &self.app, req.project.clone(), turn, &req.last_message, req.recent_messages.clone());
    }

    fn present(
        &self,
        req: Request,
        class: Classification,
    ) -> Pin<Box<dyn Future<Output = Decision> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            // Read live settings up front (clone out, drop the lock before any await), and record
            // this project as an active Claude Code session (for the panel's instance count).
            let (theme, text_scale, reduce_motion, suppress_in_vscode, paused, sound_enabled, sound_only_when_away, theme_faithful, sound_chime, sound_volume, answer_from_box, pause_on_alert, game_mode, keep_spotify, ai_enabled) = {
                let st = app.state::<crate::settings_window::AppState>();
                crate::settings_window::record_session(&st, &req.project_dir);
                let paused = st.paused.load(std::sync::atomic::Ordering::Relaxed);
                let cfg = st.config.lock().unwrap();
                (cfg.theme.clone(), cfg.text_scale, cfg.reduce_motion, cfg.suppress_in_vscode, paused, cfg.sound_enabled, cfg.sound_only_when_away, cfg.theme_faithful, cfg.sound_chime.clone(), cfg.sound_volume, cfg.answer_from_box, cfg.pause_on_alert, cfg.game_mode, cfg.keep_spotify_playing, cfg.quick_reply.ai.enabled)
            };
            if crate::settings_window::should_defer(paused) {
                return Decision::Ask; // global mute: defer without showing
            }

            // Serialize: only one box is shown at a time. Concurrent requests queue here.
            let sem = app.state::<Pending>().sem.clone();
            let _permit = sem.acquire_owned().await.expect("semaphore closed");

            // Capture the window the user is on (e.g. a fullscreen video) *before* our box can
            // steal focus, for a later Esc on engage. Only for qualifying kinds (the ones with an
            // OK button that can engage); clear it otherwise so a stale handle isn't reused.
            {
                let st = app.state::<crate::settings_window::AppState>();
                let qualifying = matches!(req.kind, RequestKind::Notification | RequestKind::Question);
                *st.engage_hwnd.lock().unwrap() =
                    if qualifying { foreground::foreground_window_handle() } else { None };
                *st.answer_target.lock().unwrap() =
                    if matches!(req.kind, RequestKind::Question) { foreground::find_project_vscode_window(&req.project) } else { None };
                // Reset the "heading to terminal" flag for this fresh box; it's set below only
                // if this box's resolution turns out to be OK-engage or VS-Code-focus dismiss.
                st.stay_paused_on_hide.store(false, std::sync::atomic::Ordering::Relaxed);
            }

            // Auto-pause media the moment the box appears (Question only, per pause_on_alert/
            // game_mode; waiting/Notification alerts pause on the OK click instead). The pause
            // only holds while the box is up: the box-hide handler below resumes it once the
            // question is resolved (answered OR ignored). Only the manual pause/play button
            // clears `auto_paused` to suppress that auto-resume (the user took control).
            if server::should_auto_pause(req.kind, pause_on_alert, game_mode)
                && foreground::pause_active_media(keep_spotify)
            {
                let st = app.state::<crate::settings_window::AppState>();
                st.auto_paused.store(true, std::sync::atomic::Ordering::Relaxed);
            }

            let (tx, rx) = oneshot::channel();
            *app.state::<Pending>().slot.lock().unwrap() = Some(tx);

            let project = req.project.clone();

            let at_terminal = foreground::is_matching_vscode(
                foreground::current_foreground().as_ref(), &req.project);
            let play_sound = crate::settings_window::should_play_sound(
                sound_enabled, sound_only_when_away, at_terminal);

            let kind = match req.kind {
                RequestKind::Question => "question",
                RequestKind::Approval => "approval",
                RequestKind::Notification => "notification",
            };
            let cat = category(&req.tool, &req.detail).as_str();
            let peacock = crate::peacock::resolve(&req.project_dir);

            // Freshest turn state for the summary slot — read AFTER the semaphore so a box
            // that queued behind another alert shows the summary that landed meanwhile.
            let (turn, cached_summary, has_context) = {
                let st = app.state::<crate::settings_window::AppState>();
                let turns = st.turns.lock().unwrap();
                turns.get(&req.project)
                    .map(|e| (e.turn, e.ai_summary.clone(), !e.recent_messages.is_empty()))
                    .unwrap_or((0, None, false))
            };
            let summary_expected = server::summary_expected(req.kind, ai_enabled, game_mode, has_context);

            let answerable = answer_from_box
                && matches!(req.kind, RequestKind::Question)
                && req.questions.len() == 1
                && !req.questions.first().map(|q| q.multi_select).unwrap_or(false)
                && app.state::<crate::settings_window::AppState>()
                    .answer_target.lock().unwrap().is_some();
            let payload = json!({
                "kind":         kind,
                "project":      req.project,
                "tool":         req.tool,
                "summary":      req.summary,
                "detail":       req.detail,
                "options":      req.options,
                "dangerous":    class.dangerous,
                "reasons":      class.reasons,
                "category":     cat,
                "peacockColor": peacock,
                "theme":        theme,
                "textScale":    text_scale,
                "reduceMotion": reduce_motion,
                "playSound":    play_sound,
                "themeFaithful": theme_faithful,
                "soundChime":    sound_chime,
                "soundVolume":   sound_volume,
                "answerable":    answerable,
                "summaryPending": summary_expected && cached_summary.is_none(),
                "aiSummary":      if summary_expected { cached_summary } else { None },
                "turn":           turn,
            });

            // Emit the payload to the hidden box window; the frontend will resize the window
            // to fit its content and then invoke box_ready, which positions and shows the window.
            // The two log lines bracket the webview round-trip: an "emit" with no following
            // "show:" line in box.log means the frontend broke between ma://show and box_ready.
            crate::boxlog::log(&format!("present: emit ma://show kind={kind} project={project}"));
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app2.get_webview_window("box") {
                    let _ = win.emit("ma://show", payload);
                } else {
                    crate::boxlog::log("present: no box window to emit to");
                }
            });

            // Wait for the user's click, but auto-close (→ Ask, defer to the terminal) the
            // moment they move on: switch focus into the project's VS Code, or leave the box
            // (+buffer) with the mouse for 5s. A long absolute backstop self-heals any wedge.
            //
            // We also need to know WHY it resolved, to drive the resume-media matrix below:
            // stay paused only when the user is heading to the terminal (VS-Code-focus dismiss,
            // or the OK/engage click handled separately in `engage_alert`); resume on every other
            // path (answered, ×/auto-dismiss, mouse-away, or the absolute backstop).
            enum Resolved {
                User(Decision),
                Dismiss(DismissReason),
                Backstop,
            }
            let resolved = tokio::select! {
                biased;
                r = rx => Resolved::User(r.unwrap_or(Decision::Ask)),
                reason = watch_for_dismiss(&app, &project, suppress_in_vscode) => Resolved::Dismiss(reason),
                _ = tokio::time::sleep(std::time::Duration::from_secs(600)) => Resolved::Backstop,
            };
            let vscode_dismiss = matches!(resolved, Resolved::Dismiss(DismissReason::VsCodeFocus));
            let decision = match resolved {
                Resolved::User(d) => d,
                _ => Decision::Ask,
            };
            if vscode_dismiss {
                // Focusing the matching VS Code window means the user is heading to the
                // terminal to deal with it there — keep media paused past the box-hide below.
                app.state::<crate::settings_window::AppState>()
                    .stay_paused_on_hide
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }

            // Hide the box on the main thread once the decision is in.
            let app3 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app3.get_webview_window("box") {
                    let _ = win.hide();
                }
            });

            // The captured handle/target are only valid while this box is up; clear them on hide
            // so a stale handle can never be consumed by a later engage.
            {
                let st = app.state::<crate::settings_window::AppState>();
                *st.engage_hwnd.lock().unwrap() = None;
                *st.answer_target.lock().unwrap() = None;
            }

            // Resume whatever this box auto-paused — UNLESS the user is heading to the terminal
            // (OK/engage click, or focusing the matching VS Code window), in which case media
            // should stay paused. Every other resolution (answered, ×/close, mouse-away
            // auto-dismiss, or the absolute backstop) resumes. Manual `toggle_media` is the one
            // path that clears `auto_paused` early, so the user's own control isn't fought here.
            let st = app.state::<crate::settings_window::AppState>();
            let stay_paused = st.stay_paused_on_hide.load(std::sync::atomic::Ordering::Relaxed);
            if st.auto_paused.swap(false, std::sync::atomic::Ordering::Relaxed) && !stay_paused {
                foreground::resume_active_media(keep_spotify);
            }

            decision
        })
    }
}

/// Resolves (returns) once the shown box should auto-close, so `present` can degrade it to
/// Ask and hide it. Triggers (only when `suppress_in_vscode` is ON):
///  - the user switches focus into the matching project's VS Code window (going to answer in
///    the terminal) — because in that mode the box only shows when *not* in that window, any
///    such foreground is a fresh switch; or
///  - the cursor stays outside the box (plus a buffer) continuously for 5 seconds.
///
/// With `suppress_in_vscode` OFF the box is meant to stay up until the user acts (e.g.
/// single-monitor / step-away use, watching a video on the same screen): ALL proactive
/// auto-dismiss is disabled and this never resolves. The box then only closes on a click or
/// the absolute backstop timer in `present`. (Disabling just the VS Code path isn't enough —
/// the 5-second mouse-away timer would otherwise hide the box the moment you step away.)
/// Why `watch_for_dismiss` resolved — used by `present()` to decide whether the auto-paused
/// media should stay paused (the user is heading to the terminal) or resume (they moved on/
/// stepped away).
enum DismissReason {
    /// The user switched focus into the matching project's VS Code window — heading to the
    /// terminal to answer there, so paused media should STAY paused.
    VsCodeFocus,
    /// The cursor stayed away from the box for `DISMISS_AFTER` — the user stepped away/moved
    /// on, so paused media should RESUME.
    MouseAway,
}

async fn watch_for_dismiss(app: &AppHandle, project: &str, suppress_in_vscode: bool) -> DismissReason {
    use std::time::{Duration, Instant};
    const POLL: Duration = Duration::from_millis(150);
    const DISMISS_AFTER: Duration = Duration::from_secs(5);
    const BUFFER_PX: i32 = 40;

    if !suppress_in_vscode {
        // Never proactively dismiss: keep the box up until clicked / absolute backstop fires.
        std::future::pending::<DismissReason>().await;
    }

    let mut away_since: Option<Instant> = None;
    loop {
        tokio::time::sleep(POLL).await;

        // Fast path: the user went to answer in that project's VS Code terminal. (Only reached
        // when suppression is on; with it off we returned into `pending` above.)
        if foreground::is_matching_vscode(foreground::current_foreground().as_ref(), project) {
            return DismissReason::VsCodeFocus;
        }

        // Mouse-away timer — only once the box is actually shown at the cursor.
        let Some(win) = app.get_webview_window("box") else { continue };
        if !win.is_visible().unwrap_or(false) {
            away_since = None; // box not up yet; don't count time as "away"
            continue;
        }
        let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else { continue };
        let rect = foreground::Rect {
            left: pos.x,
            top: pos.y,
            right: pos.x + size.width as i32,
            bottom: pos.y + size.height as i32,
        };
        let outside = foreground::cursor_position()
            .map(|(cx, cy)| foreground::cursor_outside(cx, cy, rect, BUFFER_PX))
            .unwrap_or(false);
        if outside {
            if away_since.get_or_insert_with(Instant::now).elapsed() >= DISMISS_AFTER {
                return DismissReason::MouseAway;
            }
        } else {
            away_since = None; // re-entered the box/buffer → reset the timer
        }
    }
}

/// Called by the frontend once it has loaded and registered the `ma://show` listener.
/// Hides the off-screen warm-up window (see the launch warm-up in `lib.rs`) — unless a
/// real box is already pending, in which case we must not clobber a request that arrived
/// during startup.
#[tauri::command]
pub fn warm_done(app: AppHandle) {
    if app.state::<Pending>().slot.lock().unwrap().is_some() {
        return;
    }
    if let Some(win) = app.get_webview_window("box") {
        let _ = win.hide();
    }
}

/// Called by the frontend after it has resized the box window to fit its content.
/// Positions the box so the primary button (`anchor_x`/`anchor_y`, CSS px from the window's
/// top-left — the Approve button's center) lands under the cursor, monitor-clamped, then shows
/// it. Anchoring the button at the cursor means one-click approval and keeps the box growing
/// *upward*, so its bottom (the buttons) can never fall off the screen.
#[tauri::command]
pub fn box_ready(app: AppHandle, anchor_x: f64, anchor_y: f64) {
    if let Some(win) = app.get_webview_window("box") {
        // A Show Desktop (Win+D) while a box was up leaves this window minimized, and a
        // plain show() on a minimized window keeps it invisible forever — restore it first.
        if win.is_minimized().unwrap_or(false) {
            crate::boxlog::log("box_ready: window was minimized -> unminimizing");
            let _ = win.unminimize();
        }
        if crate::settings_window::take_centered_box() {
            crate::center_box_on_screen(&app, &win); // "Test box" preview → screen center
        } else {
            crate::position_box_at_cursor(&app, &win, Some((anchor_x, anchor_y)));
        }
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        crate::verify_box_on_screen(&app, &win);
    } else {
        crate::boxlog::log("box_ready: no box window exists");
    }
}

/// Called by the frontend when the user clicks OK on a qualifying (waiting/question) alert —
/// the affirmative "I'm dealing with it now" action. Pauses media and/or exits fullscreen per
/// the live settings. A no-op when `game_mode` is on. Ignoring the box (× / auto-dismiss) does
/// not call this, so it never fires for ignored alerts.
///
/// Sets `stay_paused_on_hide`: OK means the user is heading to the terminal, so the box-hide
/// handler in `present()` must NOT resume whatever this box auto-paused (Question only —
/// `auto_paused` is never set for a Notification, so this is harmless there).
#[tauri::command]
pub fn engage_alert(app: AppHandle) {
    let (pause, exit_fs, game, keep_spotify) = {
        let st = app.state::<crate::settings_window::AppState>();
        let cfg = st.config.lock().unwrap();
        (cfg.pause_on_alert, cfg.exit_fullscreen_on_alert, cfg.game_mode, cfg.keep_spotify_playing)
    };
    app.state::<crate::settings_window::AppState>()
        .stay_paused_on_hide
        .store(true, std::sync::atomic::Ordering::Relaxed);
    if game {
        return;
    }
    // Exit fullscreen FIRST — it steals foreground to the watched window so its Esc lands.
    // The pause MUST come after: a media key injected *before* this foreground change races
    // it and gets dropped/misrouted (the box was still foreground when it was queued). Sending
    // the pause last, against the now-stable foreground, makes it reliable — and by then the
    // video is already windowed, so the media key pauses it cleanly either way.
    if exit_fs {
        let hwnd = {
            let st = app.state::<crate::settings_window::AppState>();
            let x = *st.engage_hwnd.lock().unwrap();
            x
        };
        if let Some(h) = hwnd {
            if foreground::is_fullscreen(h) {
                foreground::exit_fullscreen(h);
            }
        }
    }
    if pause {
        foreground::pause_active_media(keep_spotify);
    }
}

/// Manual media toggle from the box's pause/play button. Clears `auto_paused` — using it means
/// the user took control, so resume-on-ignore won't fight them.
#[tauri::command]
pub fn toggle_media(app: AppHandle) {
    let keep = { app.state::<crate::settings_window::AppState>().config.lock().unwrap().keep_spotify_playing };
    app.state::<crate::settings_window::AppState>().auto_paused.store(false, std::sync::atomic::Ordering::Relaxed);
    foreground::toggle_active_media(keep);
}

/// Answer a single-select question by selecting option `index` (1-based) in the live terminal
/// picker: focus the project's VS Code window (found by enumeration in `present()`) and type the
/// digit. A no-op when no unique match was found (the frontend then defers to the terminal as
/// usual). Best-effort: any failure just leaves the picker untouched. Does NOT clear
/// `auto_paused` — answering resolves the box, but the media it paused should keep resuming via
/// the box-hide handler in `present()`, same as ignoring it; only pause-while-the-box-is-up is
/// intended. After typing, returns focus to the window the user was on (see the return hop
/// below), unless the spike-gated constants say otherwise.
#[tauri::command]
pub fn answer_question(app: AppHandle, index: usize) {
    let st = app.state::<crate::settings_window::AppState>();
    let target = { *st.answer_target.lock().unwrap() };
    let Some(target) = target else { return }; // no unique VS Code window → no-op (frontend defers)
    let Some(keys) = foreground::single_select_input(index) else { return };
    // SINGLE_SELECT_COMMIT_WITH_ENTER from the Task 1 spike (default false = bare digit commits).
    const COMMIT_WITH_ENTER: bool = false;
    foreground::type_text(target, &keys, COMMIT_WITH_ENTER);

    // Return focus to the window you were on when the box appeared (the video/Firefox), so
    // answering doesn't yank you out of what you were doing. A short settle lets the digit land
    // in the picker before the foreground changes (an early switch can drop the queued key —
    // the same race the media-pause ordering guards against). RETURN_FOCUS=false is the safe
    // fallback (land on VS Code) if the spike shows the restore is unreliable.
    const RETURN_FOCUS: bool = true;
    const SETTLE_MS: u64 = 60;
    if RETURN_FOCUS {
        let return_to = { *st.engage_hwnd.lock().unwrap() };
        if let Some(back) = return_to {
            std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS));
            foreground::focus_window(back);
        }
    }
}

/// Tauri command called by the frontend when the user clicks Approve / Deny / Dismiss.
/// `decision` is one of "allow", "deny", or "ask".
#[tauri::command]
pub fn submit_decision(app: AppHandle, decision: String) {
    let d = match decision.as_str() {
        "allow" => Decision::Allow,
        "deny" => Decision::Deny,
        _ => Decision::Ask,
    };
    if let Some(tx) = app.state::<Pending>().slot.lock().unwrap().take() {
        let _ = tx.send(d);
    } else if let Some(win) = app.get_webview_window("box") {
        // No pending real request (e.g. the tray "Test box" preview) — nothing to decide,
        // so just dismiss the box on any button/close click.
        let _ = win.hide();
    }
}
