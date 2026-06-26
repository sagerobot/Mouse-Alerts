use classify::Classification;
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

impl Presenter for TauriPresenter {
    fn present(
        &self,
        req: Request,
        class: Classification,
    ) -> Pin<Box<dyn Future<Output = Decision> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            // Serialize: only one box is shown at a time. Concurrent requests queue here.
            let sem = app.state::<Pending>().sem.clone();
            let _permit = sem.acquire_owned().await.expect("semaphore closed");

            let (tx, rx) = oneshot::channel();
            *app.state::<Pending>().slot.lock().unwrap() = Some(tx);

            let project = req.project.clone();

            let kind = match req.kind {
                RequestKind::Question => "question",
                RequestKind::Approval => "approval",
                RequestKind::Notification => "notification",
            };
            let payload = json!({
                "kind":      kind,
                "project":   req.project,
                "tool":      req.tool,
                "summary":   req.summary,
                "detail":    req.detail,
                "dangerous": class.dangerous,
                "reasons":   class.reasons,
            });

            // Emit the payload to the hidden box window; the frontend will resize the window
            // to fit its content and then invoke box_ready, which positions and shows the window.
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app2.get_webview_window("box") {
                    let _ = win.emit("ma://show", payload);
                }
            });

            // Wait for the user's click, but auto-close (→ Ask, defer to the terminal) the
            // moment they move on: switch focus into the project's VS Code, or leave the box
            // (+buffer) with the mouse for 5s. A long absolute backstop self-heals any wedge.
            let decision = tokio::select! {
                biased;
                r = rx => r.unwrap_or(Decision::Ask),
                _ = watch_for_dismiss(&app, &project) => Decision::Ask,
                _ = tokio::time::sleep(std::time::Duration::from_secs(600)) => Decision::Ask,
            };

            // Hide the box on the main thread once the decision is in.
            let app3 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app3.get_webview_window("box") {
                    let _ = win.hide();
                }
            });

            decision
        })
    }
}

/// Resolves (returns) once the shown box should auto-close, so `present` can degrade it to
/// Ask and hide it. Two triggers:
///  - the user switches focus into the matching project's VS Code window (going to answer in
///    the terminal) — because the box only shows when *not* in that window, any such
///    foreground is a fresh switch; or
///  - the cursor stays outside the box (plus a buffer) continuously for 5 seconds.
async fn watch_for_dismiss(app: &AppHandle, project: &str) {
    use std::time::{Duration, Instant};
    const POLL: Duration = Duration::from_millis(150);
    const DISMISS_AFTER: Duration = Duration::from_secs(5);
    const BUFFER_PX: i32 = 40;

    let mut away_since: Option<Instant> = None;
    loop {
        tokio::time::sleep(POLL).await;

        // Fast path: the user went to answer in that project's VS Code terminal.
        if foreground::is_matching_vscode(foreground::current_foreground().as_ref(), project) {
            return;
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
                return;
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
/// Positions the box at the cursor (monitor-clamped) and shows it.
#[tauri::command]
pub fn box_ready(app: AppHandle) {
    if let Some(win) = app.get_webview_window("box") {
        crate::position_box_at_cursor(&app, &win);
        let _ = win.show();
        let _ = win.set_always_on_top(true);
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
    }
}
