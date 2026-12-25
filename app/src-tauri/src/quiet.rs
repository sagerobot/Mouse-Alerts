//! When no alert may come up, and what becomes of them. The bubbles show who needs the user meanwhile, without calling. An
//! approval or a question comes up once it is over, if it is still open; an agent that has finished only does when the
//! user was away.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager};

use crate::settings_window::{persist, AppState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The user switched alerts off, for a while or until they switch them on.
    Muted,
    /// One of the quiet hours they chose.
    Hours,
    /// They aren't there to see it.
    Away,
    /// Something in full screen is in front, in game mode.
    Game,
    Presenting,
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// `HH:MM` in minutes since midnight.
fn minutes(time: &str) -> Option<u16> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Whether `now` is between those times, also over midnight.
fn is_between(from: &str, to: &str, now: u16) -> bool {
    match (minutes(from), minutes(to)) {
        (Some(from), Some(to)) if from <= to => (from..to).contains(&now),
        (Some(from), Some(to)) => now >= from || now < to,
        _ => false,
    }
}

/// Why it is quiet now; `None` when alerts may come up.
pub fn why(app: &AppHandle) -> Option<Why> {
    let st = app.state::<AppState>();
    let (game_mode, presenting) = {
        let cfg = st.config.lock().unwrap();
        if st.paused.load(Ordering::Relaxed) || cfg.muted_until > now_secs() {
            return Some(Why::Muted);
        }
        if cfg.quiet_hours && is_between(&cfg.quiet_from, &cfg.quiet_to, foreground::time_of_day()) {
            return Some(Why::Hours);
        }
        (cfg.game_mode, cfg.quiet_presenting)
    };
    if foreground::is_away() {
        return Some(Why::Away);
    }
    if presenting && foreground::is_presenting() {
        return Some(Why::Presenting);
    }
    let plays = || foreground::fullscreen_window().is_some()
        && foreground::current_foreground().is_some_and(|front| foreground::is_game_like(&front.process_name));
    (game_mode && plays()).then_some(Why::Game)
}

/// Resolves once alerts may come up again, and that isn't only for a moment, as between two programs.
pub async fn over(app: &AppHandle) {
    const LOOK: Duration = Duration::from_millis(500);
    const STAYS: Duration = Duration::from_secs(2);
    let mut since = None;
    loop {
        if why(app).is_some() {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= STAYS {
            return;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// No alerts for so many minutes; 0: they are on again, and less: until the user switches them on.
#[tauri::command]
pub fn set_quiet(app: AppHandle, minutes: i64) {
    let st = app.state::<AppState>();
    st.paused.store(minutes < 0, Ordering::Relaxed);
    {
        let mut cfg = st.config.lock().unwrap();
        cfg.muted_until = if minutes > 0 { now_secs() + minutes * 60 } else { 0 };
        persist(&cfg);
    }
    tell(&app);
}

pub fn is_muted(app: &AppHandle) -> bool {
    why(app) == Some(Why::Muted)
}

/// The tray and the settings show whether it is quiet.
fn tell(app: &AppHandle) {
    let update = app.state::<AppState>().update.lock().unwrap().clone();
    crate::refresh_tray(app, update.as_ref());
    if let Some(tray) = app.state::<AppState>().tray.lock().unwrap().as_ref() {
        let _ = tray.set_tooltip(Some(if why(app).is_some() { "Mouse Alerts: quiet now" } else { "Mouse Alerts" }));
    }
    let _ = app.emit("ma://settings-changed", ());
}

/// Notice when it gets quiet by itself, or is over.
pub async fn run(app: AppHandle) {
    let mut was = None;
    loop {
        let now = why(&app);
        if now != was {
            was = now;
            let to = app.clone();
            let _ = app.run_on_main_thread(move || tell(&to)); // a click in the tray's menu holds the tray there
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_go_over_midnight() {
        let at = |h: u16, m: u16| h * 60 + m;
        for (time, is_quiet) in [(at(21, 59), false), (at(22, 0), true), (at(0, 0), true), (at(6, 59), true), (at(7, 0), false)] {
            assert_eq!(is_between("22:00", "07:00", time), is_quiet, "{time}");
        }
        assert!(is_between("12:00", "13:30", at(13, 29)) && !is_between("12:00", "13:30", at(13, 30)));
        assert!(!is_between("08:00", "08:00", at(8, 0))); // no time at all, rather than all day
        assert!(!is_between("", "07:00", 0) && !is_between("25:00", "07:00", 0));
    }
}
