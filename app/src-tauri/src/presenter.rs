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

            // Show the box at the cursor and emit the payload — must run on the main thread.
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app2.get_webview_window("box") {
                    crate::position_box_at_cursor(&app2, &win);
                    let _ = win.emit("ma://show", payload);
                    let _ = win.show();
                    let _ = win.set_always_on_top(true);
                }
            });

            // Block until the user makes a decision (or the sender is dropped → Ask).
            let decision = rx.await.unwrap_or(Decision::Ask);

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
