//! Diagnostic: dump every SMTC media session and mark which one is "current".
//! Run: cargo run -p foreground --example smtc_dump

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as SessionManager;

    let manager = SessionManager::RequestAsync()?.get()?;
    let current_id = manager
        .GetCurrentSession()
        .and_then(|s| s.SourceAppUserModelId())
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "<none>".into());
    println!("GetCurrentSession -> {current_id}");

    let sessions = manager.GetSessions()?;
    println!("All sessions ({}):", sessions.Size()?);
    for s in sessions {
        let id = s
            .SourceAppUserModelId()
            .map(|x| x.to_string())
            .unwrap_or_else(|_| "<err>".into());
        let status = s
            .GetPlaybackInfo()
            .and_then(|i| i.PlaybackStatus())
            .map(|st| format!("{st:?}"))
            .unwrap_or_else(|e| format!("<err {e}>"));
        let marker = if id == current_id { "  <== CURRENT" } else { "" };
        println!("  {id}: {status}{marker}");
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
