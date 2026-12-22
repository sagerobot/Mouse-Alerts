//! What is new from the agents: the messages the user has not seen, however fast they went by, and the
//! first thing an agent says back after the user wrote to it.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use server::transcript::{Item, Transcript, Who};
use tauri::{AppHandle, Manager};

/// How often to look for new messages, and while the user waits for an answer.
const TICK: Duration = Duration::from_secs(1);
const SOON: Duration = Duration::from_millis(300);

/// The messages of a session the user has not seen. They go by a hash, because their places change when
/// the user goes back to an earlier point.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Unread {
    /// The newest one there was; 0 before the first.
    last: u64,
    messages: Vec<u64>,
}

impl Unread {
    /// `said` is all the agent has said by now.
    fn take_in(&mut self, said: &[u64]) {
        let new = match said.iter().rposition(|m| *m == self.last) {
            Some(at) => &said[at + 1..],
            None if self.last == 0 => said,
            None => &[], // the user went back; what is left was there before
        };
        self.messages.extend(new);
        self.messages.retain(|m| said.contains(m));
        self.last = said.last().copied().unwrap_or_default();
    }
}

/// Something the user wrote, that has no answer yet.
struct Awaited {
    text: String,
    /// The extent of the conversation before it.
    from: usize,
}

#[derive(Default)]
pub struct News {
    unread: Mutex<HashMap<String, Unread>>,
    awaited: Mutex<HashMap<String, Awaited>>,
}

/// Never 0.
fn mark(item: &Item) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&item.at, &item.text).hash(&mut hasher);
    hasher.finish().max(1)
}

impl News {
    pub fn count(&self, session: &str) -> usize {
        self.unread.lock().unwrap().get(session).map_or(0, |u| u.messages.len())
    }

    /// Look at what `session` has said by now. True if there is something new.
    pub fn take_in(&self, session: &str, t: &Transcript) -> bool {
        let live = t.live();
        let mut all = self.unread.lock().unwrap();
        let newest = live.iter().rev().find(|i| i.who == Who::Agent).map_or(0, |i| mark(i));
        let Some(unread) = all.get_mut(session) else {
            // What was said before we knew this session is not news.
            all.insert(session.into(), Unread { last: newest, messages: Vec::new() });
            return true;
        };
        if unread.last == newest {
            return false;
        }
        unread.take_in(&live.iter().filter(|i| i.who == Who::Agent).map(|i| mark(i)).collect::<Vec<_>>());
        true
    }

    /// Where in the conversation the unread messages are.
    pub fn places(&self, session: &str, t: &Transcript) -> Vec<usize> {
        let all = self.unread.lock().unwrap();
        let Some(unread) = all.get(session).filter(|u| !u.messages.is_empty()) else { return Vec::new() };
        t.live().iter().enumerate().filter(|(_, i)| i.who == Who::Agent && unread.messages.contains(&mark(i))).map(|(at, _)| at).collect()
    }

    fn read(&self, app: &AppHandle, session: &str, messages: &[u64]) {
        if let Some(unread) = self.unread.lock().unwrap().get_mut(session) {
            unread.messages.retain(|m| !messages.contains(m));
        }
        save(app);
        crate::dock::changed(app);
    }

    fn answer(&self, session: &str, t: &Transcript) -> Option<Item> {
        let mut awaited = self.awaited.lock().unwrap();
        let asked = awaited.get(session)?;
        let answer = t.answer_to(&asked.text, asked.from)?.clone();
        awaited.remove(session);
        Some(answer)
    }
}

/// The user saw the messages at `places` of the conversation as it was at `version`.
#[tauri::command]
pub async fn chat_seen(app: AppHandle, session: String, version: u64, places: Vec<usize>) -> Result<(), String> {
    let seen: Vec<u64> = crate::chat::read(&app, session.clone(), move |t, _| {
        if t.is_rewritten(version) {
            return Vec::new();
        }
        let live = t.live();
        places.iter().filter_map(|at| live.get(*at)).map(|i| mark(i)).collect()
    }).await?;
    app.state::<News>().read(&app, &session, &seen);
    Ok(())
}

/// The user dealt with the box that showed what `session` said last.
pub fn saw_last(app: &AppHandle, session: &str) {
    let (app, session) = (app.clone(), session.to_string());
    tauri::async_runtime::spawn(async move {
        let last = crate::chat::read(&app, session.clone(), |t, _| {
            t.live().iter().rev().find(|i| i.who == Who::Agent).map(|i| mark(i))
        }).await;
        if let Ok(Some(last)) = last {
            app.state::<News>().read(&app, &session, &[last]);
        }
    });
}

/// All of a first answer has been in the dock for `ms`. The user saw it if they were there.
#[tauri::command]
pub fn dock_peeked(app: AppHandle, session: String, message: String, ms: u64) {
    if foreground::idle() < Duration::from_millis(ms) {
        app.state::<News>().read(&app, &session, &message.parse().map_or(Vec::new(), |m| vec![m]));
    }
}

/// How much `session` has said, right before the user writes to it: for [`wrote`].
pub async fn extent(app: &AppHandle, session: &str) -> Option<usize> {
    crate::chat::read(app, session.into(), |t, _| t.extent()).await.ok()
}

/// The user wrote `text` to `session`: watch for what it says first.
pub fn wrote(app: &AppHandle, session: &str, text: String, from: Option<usize>) {
    if let Some(from) = from {
        app.state::<News>().awaited.lock().unwrap().insert(session.into(), Awaited { text, from });
    }
}

/// Keep up with what the agents say, for as long as the app runs.
pub async fn run(app: AppHandle) {
    let news = app.state::<News>();
    *news.unread.lock().unwrap() = file().and_then(|f| std::fs::read(f).ok())
        .and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
    loop {
        let sessions = crate::dock::listed(&app);
        news.awaited.lock().unwrap().retain(|session, _| sessions.contains(session));
        let mut is_new = false;
        for session in sessions {
            let look = {
                let (app, session) = (app.clone(), session.clone());
                move |t: &mut Transcript, _: &_| {
                    let news = app.state::<News>();
                    (news.take_in(&session, t), news.answer(&session, t))
                }
            };
            let Ok((more, answer)) = crate::chat::read(&app, session.clone(), look).await else { continue };
            is_new |= more;
            if let Some(answer) = answer {
                crate::dock::peek(&app, &session, &answer.text, mark(&answer));
            }
        }
        if is_new {
            save(&app);
            crate::dock::changed(&app);
        }
        let pause = if news.awaited.lock().unwrap().is_empty() { TICK } else { SOON };
        tokio::time::sleep(pause).await;
    }
}

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("unread.json"))
}

fn save(app: &AppHandle) {
    let sessions = crate::dock::listed(app);
    let news = app.state::<News>();
    let mut all = news.unread.lock().unwrap();
    all.retain(|session, _| sessions.contains(session));
    if let Some((file, json)) = file().zip(serde_json::to_vec(&*all).ok()) {
        let _ = std::fs::write(file, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_came_since_is_unread_and_it_stays_so_until_seen() {
        let mut unread = Unread { last: 2, messages: Vec::new() };
        unread.take_in(&[1, 2]);
        assert!(unread.messages.is_empty());
        unread.take_in(&[1, 2, 3, 4]);
        unread.messages.retain(|m| *m != 4); // the last one was on the screen, the one before went by
        unread.take_in(&[1, 2, 3, 4, 5]);
        assert_eq!(unread, Unread { last: 5, messages: vec![3, 5] });
    }

    #[test]
    fn all_of_a_new_session_is_news_and_going_back_brings_nothing_up_again() {
        let mut unread = Unread::default();
        unread.take_in(&[1, 2, 3]);
        assert_eq!(unread.messages, [1, 2, 3]);
        unread.messages = vec![2, 3];
        unread.take_in(&[1, 2]); // went back to before 3
        assert_eq!(unread, Unread { last: 2, messages: vec![2] });
        unread.take_in(&[1, 2, 9]);
        assert_eq!(unread.messages, [2, 9]);
    }
}
