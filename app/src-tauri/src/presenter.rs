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

            let kind = match req.kind {
                RequestKind::Question => "question",
                RequestKind::Approval => "approval",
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

            // Backstop against a permanent wedge: if the box can never be shown/answered
            // (webview crash, or a request racing webview startup) we must not block forever
            // holding the serialization permit. A long timeout (1h) is far beyond any real
            // user wait, so it only ever fires to self-heal a wedge, degrading to Ask.
            let decision = match tokio::time::timeout(std::time::Duration::from_secs(3600), rx).await {
                Ok(Ok(d)) => d,
                _ => Decision::Ask, // timeout elapsed OR sender dropped → fail safe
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
