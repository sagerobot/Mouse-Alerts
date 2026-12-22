//! What is playing, for the button in the chat.

use foreground::Media;
use tauri::{AppHandle, Manager};

use crate::presenter::bounded;

/// The video or song that is on, or was paused last: `Media` in `media.ts`.
#[tauri::command]
pub async fn now_playing() -> Option<Media> {
    bounded(foreground::now_playing).await.flatten()
}

/// The icon of `app`: a square of RGBA pixels.
#[tauri::command]
pub async fn media_icon(app: String) -> Result<tauri::ipc::Response, String> {
    bounded(move || foreground::app_icon(&app)).await.flatten().map(tauri::ipc::Response::new).ok_or_else(|| "no icon".into())
}

/// Pause what `player` plays, or go on with it.
#[tauri::command]
pub async fn play_or_pause(app: AppHandle, player: String) {
    // The user took over: the box no longer has anything to resume.
    app.state::<crate::settings_window::AppState>().auto_paused.store(false, std::sync::atomic::Ordering::Relaxed);
    bounded(move || foreground::play_or_pause(&player)).await;
}
