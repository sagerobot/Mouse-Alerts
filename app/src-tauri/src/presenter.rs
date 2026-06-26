use classify::Classification;
use protocol::{Decision, Request, RequestKind};
use serde_json::json;
use server::Presenter;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

/// Holds the oneshot sender that `submit_decision` fires when the user clicks a button.
#[derive(Default)]
pub struct Pending(pub Mutex<Option<oneshot::Sender<Decision>>>);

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
            let (tx, rx) = oneshot::channel();
            *app.state::<Pending>().0.lock().unwrap() = Some(tx);

            let kind = match req.kind {
                RequestKind::Question => "question",
                _ => "approval",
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
    if let Some(tx) = app.state::<Pending>().0.lock().unwrap().take() {
        let _ = tx.send(d);
    }
}
