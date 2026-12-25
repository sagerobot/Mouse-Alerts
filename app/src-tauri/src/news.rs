//! What is new from the agents: the messages the user has not seen, however fast they went by. The dock
//! shows them as they come, first of all the answer to something the user wrote.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use server::transcript::{Item, Transcript, Who};
use tauri::{AppHandle, Manager};

use crate::settings_window::AppState;

/// How much of a conversation the card beside a bubble shows.
pub const MOST_RECENT: usize = 12;

/// How often to look for new messages, and while the user waits for an answer.
const TICK: Duration = Duration::from_secs(1);
const SOON: Duration = Duration::from_millis(300);
/// The dock lists no more unread messages than this; the chat has them all.
const MOST: usize = 40;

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
    /// By session, the last message that [`News::progress`] gave out.
    told: Mutex<HashMap<String, u64>>,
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

    /// The user has seen all that `session` said.
    pub fn has_read(&self, session: &str) -> bool {
        self.unread.lock().unwrap().get(session).is_some_and(|u| u.messages.is_empty())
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

    /// The unread messages themselves, for `Glimpse` in `dock-ui.ts`.
    pub fn messages(&self, session: &str, t: &Transcript) -> Vec<Value> {
        let (places, live) = (self.places(session, t), t.live());
        places[places.len().saturating_sub(MOST)..].iter().map(|at| message(live[*at])).collect()
    }

    /// What both said last, the newest at the end.
    pub fn recent(&self, session: &str, t: &Transcript) -> Vec<Value> {
        let all = self.unread.lock().unwrap();
        let unread = all.get(session).map_or(&[][..], |u| &u.messages);
        let mut last: Vec<Value> = t.live().iter().rev().filter(|i| i.who != Who::Step && !i.text.is_empty()).take(MOST_RECENT).map(|i| {
            let mut shown = message(i);
            shown["mine"] = json!(i.who == Who::User);
            shown["seen"] = json!(!unread.contains(&mark(i)));
            shown
        }).collect();
        last.reverse();
        last
    }

    /// What it said since the last look, and then went on with its work. What it ends on is for the box.
    fn progress(&self, session: &str, t: &Transcript) -> Vec<Item> {
        let live = t.live();
        let said: Vec<&Item> = live.windows(2).filter(|w| w[0].who == Who::Agent && w[1].who != Who::User).map(|w| w[0]).collect();
        let last = said.last().map_or(0, |i| mark(i));
        let Some(told) = self.told.lock().unwrap().insert(session.into(), last).filter(|told| *told != last) else { return Vec::new() };
        let Some(from) = said.iter().rposition(|i| mark(i) == told).map(|at| at + 1).or((told == 0).then_some(0)) else { return Vec::new() };
        let all = self.unread.lock().unwrap();
        let unread = all.get(session).map_or(&[][..], |u| &u.messages);
        said[from..].iter().filter(|i| unread.contains(&mark(i))).map(|i| (*i).clone()).collect()
    }

    fn read(&self, app: &AppHandle, session: &str, messages: &[u64]) {
        if let Some(unread) = self.unread.lock().unwrap().get_mut(session) {
            unread.messages.retain(|m| !messages.contains(m));
        }
        save(app);
        if self.has_read(session) {
            crate::dock::seen(app, session);
        }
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
    if let Some(project) = crate::room::project_of(&session) {
        crate::room::seen(&app, project, version, &places);
        return Ok(());
    }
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
        let (more, this) = (app.clone(), session.clone());
        let last = crate::chat::read(&app, session.clone(), move |t, _| {
            more.state::<News>().take_in(&this, t); // or it would count as unread after this
            t.live().iter().rev().find(|i| i.who == Who::Agent).map(|i| mark(i))
        }).await;
        if let Ok(Some(last)) = last {
            app.state::<News>().read(&app, &session, &[last]);
        }
    });
}

/// The user read these in the dock.
#[tauri::command]
pub fn dock_read(app: AppHandle, session: String, ids: Vec<String>) {
    if let Some(project) = crate::room::project_of(&session) {
        return crate::room::read_in_dock(&app, project, &ids);
    }
    let messages: Vec<u64> = ids.iter().filter_map(|id| id.parse().ok()).collect();
    app.state::<News>().read(&app, &session, &messages);
}

/// `Message` in `dock-ui.ts`. The id goes as text, because JavaScript would round it.
pub fn message(item: &Item) -> Value {
    const CHARS: usize = 1500;
    let mut text: String = item.text.chars().take(CHARS).collect();
    if text.len() < item.text.len() {
        text.push('…');
    }
    json!({ "id": mark(item).to_string(), "text": text })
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
        news.told.lock().unwrap().retain(|session, _| sessions.contains(session));
        crate::icons::watch(&app, &sessions).await;
        // Read all the same, or it would all pop up afterwards.
        let is_quiet = crate::quiet::why(&app).is_some();
        let shows_all = app.state::<AppState>().config.lock().unwrap().dock_messages;
        let mut is_new = false;
        for session in sessions {
            let look = {
                let (app, session) = (app.clone(), session.clone());
                move |t: &mut Transcript, _: &_| {
                    let news = app.state::<News>();
                    (news.take_in(&session, t), news.answer(&session, t), news.progress(&session, t))
                }
            };
            let Ok((more, answer, progress)) = crate::chat::read(&app, session.clone(), look).await else { continue };
            is_new |= more;
            for item in answer.into_iter().chain(progress.into_iter().filter(|_| shows_all)) {
                if !is_quiet {
                    crate::dock::pop(&app, &session, message(&item));
                }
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
        let _ = crate::store::replace(&file, json);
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
    fn a_message_pops_once_and_only_when_the_agent_goes_on_by_itself() {
        let file = std::env::temp_dir().join(format!("ma-news-{}.jsonl", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let mut t = Transcript::new(server::transcript::Agent::Omp, file.clone());
        let news = News::default();
        let mut parent = 0;
        let mut add = |role: &str, content: Value| -> Vec<String> {
            use std::io::Write;
            let line = json!({"type": "message", "id": (parent + 1).to_string(), "parentId": parent.to_string(),
                "timestamp": format!("2026-01-01T00:00:{parent:02}Z"), "message": {"role": role, "content": content}});
            parent += 1;
            writeln!(std::fs::OpenOptions::new().append(true).open(&file).unwrap(), "{line}").unwrap();
            t.update().unwrap();
            news.take_in("s", &t);
            news.progress("s", &t).into_iter().map(|i| i.text).collect()
        };
        let text = |text: &str| json!({"type": "text", "text": text});
        let call = |id: &str| json!({"type": "toolCall", "id": id, "name": "bash", "arguments": {"command": "x"}});
        assert!(add("user", json!([text("Go")])).is_empty());
        assert_eq!(add("assistant", json!([text("Looking."), call("1")])), ["Looking."]);
        assert!(add("assistant", json!([call("2")])).is_empty());
        assert!(add("assistant", json!([text("Done. Ship it?")])).is_empty()); // the box has this one
        assert!(add("user", json!([text("Yes")])).is_empty());
        assert_eq!(add("assistant", json!([text("Shipping."), call("3")])), ["Shipping."]);
        let _ = std::fs::remove_file(&file);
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
