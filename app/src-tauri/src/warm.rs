//! Keeps the AI's cache of a chat warm. While it lasts, the next message has the chat read at a fraction of the
//! price; every use starts its time over. So the add-on in the agent uses it once in a while with a tiny question
//! on the side, which the chat never shows.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use server::transcript::Cache;
use tauri::{AppHandle, Manager};

use crate::presenter::Pending;

const TICK: Duration = Duration::from_secs(5);
/// So many times in a row without a real message, it waits for the next one. Much later than this, keeping the
/// cache would cost as much as having the chat read again.
const MOST: u32 = 12;
/// With less than this left it might come too late, and then it would pay for all of it.
const TOO_LATE_SECS: u64 = 10;
/// Then the add-on isn't going to answer any more.
const ANSWER_SECS: u64 = 90;
const TRIES: u32 = 3;
/// What is known of a chat is dropped after this.
const FORGET_SECS: u64 = 7 * 86_400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Chat {
    /// The user wants it kept warm.
    on: bool,
    /// When the agent itself last used the cache, in seconds since 1970, as all times here.
    used: u64,
    /// When we did, and how often since then.
    warmed: u64,
    times: u32,
    #[serde(skip)]
    asked: u64,
    #[serde(skip)]
    failed: u32,
    #[serde(skip)]
    error: Option<String>,
}

impl Chat {
    /// The agent used the cache at `used`.
    fn see(&mut self, used: u64) {
        if used > self.used {
            *self = Chat { on: self.on, used, ..Default::default() };
        }
    }

    fn runs_out(&self, lasts: u64) -> u64 {
        self.used.max(self.warmed) + lasts
    }

    fn is_busy(&self, now: u64) -> bool {
        self.asked > 0 && now < self.asked + ANSWER_SECS
    }

    fn is_due(&self, lasts: u64, now: u64) -> bool {
        let left = self.runs_out(lasts).saturating_sub(now);
        self.on && self.times < MOST && self.failed < TRIES && !self.is_busy(now) && left > TOO_LATE_SECS && left <= early(lasts)
    }

    fn answered(&mut self, read: u64, written: u64, error: Option<String>, now: u64) {
        self.asked = 0;
        if error.is_none() && read > written {
            (self.warmed, self.failed, self.error) = (now, 0, None);
            self.times += 1;
            return;
        }
        // Read anew instead: trying again would only cost that again.
        self.failed = if error.is_some() { self.failed + 1 } else { TRIES };
        self.error = Some(error.unwrap_or_else(|| "The AI had already forgotten this chat.".into()));
    }
}

/// How long before a cache that `lasts` so long runs out to use it.
fn early(lasts: u64) -> u64 {
    (lasts / 10).clamp(60, 300)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Default)]
pub struct Warm(Mutex<Option<HashMap<String, Chat>>>);

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("warm.json"))
}

/// Do something with what is known of `session`, and keep it if that changed.
fn with<T>(app: &AppHandle, session: &str, act: impl FnOnce(&mut Chat) -> T) -> T {
    let state = app.state::<Warm>();
    let mut all = state.0.lock().unwrap();
    let all = all.get_or_insert_with(|| file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    let mut chat = all.get(session).cloned().unwrap_or_default();
    let done = act(&mut chat);
    let before = all.insert(session.into(), chat.clone()).unwrap_or_default();
    if (before.on, before.warmed) != (chat.on, chat.warmed) {
        let old = now().saturating_sub(FORGET_SECS);
        all.retain(|_, c| c.used.max(c.warmed) > old);
        if let Some((file, json)) = file().zip(serde_json::to_vec(all).ok()) {
            let _ = crate::store::replace(&file, json);
        }
    }
    done
}

/// `Cache` in `dock-ui.ts`: what the chat's file says, and what we did since.
pub fn shown(app: &AppHandle, session: &str, cache: Option<&Cache>) -> Value {
    let Some((cache, used)) = cache.and_then(|c| Some((c, crate::boxlog::secs(&c.at)?))) else { return Value::Null };
    let can = crate::omp::can_warm(app, session) || app.state::<Pending>().replies.can_warm(session);
    let (now, lasts) = (now(), u64::from(cache.lasts));
    with(app, session, |chat| {
        chat.see(used);
        json!({
            "at": if chat.warmed > chat.used { crate::boxlog::utc(chat.warmed) } else { cache.at.clone() },
            "lasts": cache.lasts, "tokens": cache.tokens,
            "warm": {
                "can": can, "on": chat.on, "busy": chat.is_busy(now), "error": chat.error, "rests": chat.times >= MOST,
                "for": u64::from(MOST) * lasts.saturating_sub(early(lasts)),
            },
        })
    })
}

/// Whether the user wants that of `session`, and it still goes on.
pub fn is_kept(app: &AppHandle, session: &str) -> bool {
    with(app, session, |chat| chat.on && chat.times < MOST && chat.failed < TRIES)
}

async fn cache_of(app: &AppHandle, session: &str) -> Option<Cache> {
    crate::chat::read(app, session.into(), |t, _| t.cache().cloned()).await.ok().flatten()
}

fn ask(app: &AppHandle, session: &str) -> bool {
    let runs_here = crate::omp::can_warm(app, session);
    if runs_here {
        let (app, session) = (app.clone(), session.to_string());
        tauri::async_runtime::spawn(async move {
            // It doesn't say how much it read, but it is asked while the cache is still there.
            let error = crate::omp::warm(&app, &session).await.err();
            warmed(&app, &session, u64::from(error.is_none()), 0, error);
        });
    }
    let is_asked = runs_here || app.state::<Pending>().replies.warm(session);
    if is_asked {
        with(app, session, |chat| chat.asked = now());
    }
    is_asked
}

/// The user wants it now.
#[tauri::command]
pub async fn warm_now(app: AppHandle, session: String) -> Result<(), String> {
    let cache = cache_of(&app, &session).await.ok_or("This chat has no cache.")?;
    let used = crate::boxlog::secs(&cache.at).unwrap_or_default();
    let (is_busy, left) = with(&app, &session, |chat| {
        chat.see(used);
        (chat.is_busy(now()), chat.runs_out(cache.lasts.into()).saturating_sub(now()))
    });
    if is_busy {
        return Ok(());
    }
    if left <= TOO_LATE_SECS {
        return Err("It has just run out.".into());
    }
    if ask(&app, &session) { Ok(()) } else { Err("Couldn't reach that chat. Try again in a moment.".into()) }
}

#[tauri::command]
pub fn keep_warm(app: AppHandle, session: String, on: bool) {
    with(&app, &session, |chat| {
        chat.on = on;
        (chat.times, chat.failed, chat.error) = (0, 0, None);
    });
}

pub fn warmed(app: &AppHandle, session: &str, read: u64, written: u64, error: Option<String>) {
    with(app, session, |chat| chat.answered(read, written, error, now()));
}

pub async fn run(app: AppHandle) {
    loop {
        tokio::time::sleep(TICK).await;
        for session in crate::dock::listed(&app) {
            if !with(&app, &session, |chat| chat.on) {
                continue;
            }
            let Some((cache, used)) = cache_of(&app, &session).await.and_then(|c| crate::boxlog::secs(&c.at).map(|at| (c, at))) else { continue };
            let is_due = with(&app, &session, |chat| {
                chat.see(used);
                chat.is_due(cache.lasts.into(), now())
            });
            if is_due {
                ask(&app, &session);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3600;

    fn kept() -> Chat {
        Chat { on: true, used: 1000, ..Default::default() }
    }

    #[test]
    fn it_comes_shortly_before_the_end_and_never_after() {
        let end = 1000 + HOUR;
        let due = |at| kept().is_due(HOUR, at);
        assert_eq!([end - 301, end - 300, end - 11, end - 10, end, end + 9000].map(due), [false, true, true, false, false, false]);
        assert!(!Chat { on: false, ..kept() }.is_due(HOUR, end - 100));
        assert!(kept().is_due(300, 1000 + 300 - 60)); // a short one too
    }

    #[test]
    fn it_goes_on_until_the_user_has_been_silent_for_long() {
        let mut chat = kept();
        let mut at = 1000;
        for _ in 0..MOST {
            at = chat.runs_out(HOUR) - 200;
            assert!(chat.is_due(HOUR, at));
            chat.asked = at;
            assert!(!chat.is_due(HOUR, at + 5)); // one at a time
            chat.answered(9000, 10, None, at);
        }
        assert!(!chat.is_due(HOUR, chat.runs_out(HOUR) - 200));
        chat.see(at + 50);
        assert_eq!(chat, Chat { on: true, used: at + 50, ..Default::default() });
    }

    #[test]
    fn a_chat_that_was_read_anew_is_left_alone_and_a_failure_tried_again() {
        let at = 1000 + HOUR - 200;
        let mut chat = kept();
        chat.answered(0, 90_000, None, at);
        assert!(!chat.is_due(HOUR, at) && chat.error.is_some() && chat.warmed == 0);
        let mut chat = kept();
        chat.answered(0, 0, Some("offline".into()), at);
        assert!(chat.is_due(HOUR, at + 5));
        chat.answered(0, 0, Some("offline".into()), at + 5);
        chat.answered(0, 0, Some("offline".into()), at + 10);
        assert!(!chat.is_due(HOUR, at + 15));
    }
}
