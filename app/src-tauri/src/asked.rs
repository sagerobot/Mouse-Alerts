//! What the user asked for in each project: who has it, and how far it is. The agents keep the list with a tool, and the user
//! sees it (`asked.ts`). It belongs to the project, so whoever leads next goes on with the same one.
//!
//! A big job with an end gets a chat of its own ([`start_chat`]), which is an entry on the list too.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use protocol::AskedItem;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

/// The list forgets the oldest finished ones when it has more.
const MOST: usize = 200;
/// So many finished ones are shown.
const MOST_DONE: usize = 12;
const TEXT_CHARS: usize = 300;
const TITLE_CHARS: usize = 40;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// Nobody is on it yet.
    #[default]
    Open,
    Doing,
    /// It needs something from the user.
    Asks,
    Done,
    Dropped,
}

impl State {
    fn named(word: &str) -> Result<State, String> {
        serde_json::from_value(json!(word)).map_err(|_| format!("There is no state \"{word}\": use open, doing, asks, done or dropped."))
    }

    fn is_over(self) -> bool {
        matches!(self, State::Done | State::Dropped)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Item {
    id: u32,
    text: String,
    /// What the agent that has it is called; empty: nobody.
    who: String,
    state: State,
    note: String,
    /// The chat that was started for only this.
    session: Option<String>,
    /// In ms since 1970.
    at: u64,
    changed: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct List {
    last: u32,
    items: Vec<Item>,
}

#[derive(Default)]
pub struct Asked(Mutex<HashMap<String, List>>);

fn short(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

impl List {
    /// All of `changes`, or none when one can't be. `me`: what the agent that makes them is called.
    fn change(&mut self, changes: &[AskedItem], me: &str, now: u64) -> Result<(), String> {
        let mut new = self.clone();
        for c in changes {
            if c.id == 0 {
                new.last += 1;
                new.items.push(Item { id: new.last, at: now, ..Default::default() });
            }
            let id = if c.id == 0 { new.last } else { c.id };
            let item = new.items.iter_mut().find(|i| i.id == id).ok_or_else(|| format!("There is no {id} on the list."))?;
            if let Some(text) = &c.text {
                item.text = short(text, TEXT_CHARS);
            }
            if item.text.is_empty() {
                return Err("Say in `text` what the user asked for.".into());
            }
            if let Some(who) = &c.who {
                let who = who.trim().trim_start_matches('@');
                item.who = if who.eq_ignore_ascii_case("me") { me.into() } else { short(who, TITLE_CHARS) };
            }
            if let Some(state) = &c.state {
                item.state = State::named(state)?;
            }
            if let Some(note) = &c.note {
                item.note = short(note, TEXT_CHARS);
            }
            item.changed = now;
        }
        while new.items.len() > MOST {
            let oldest = new.items.iter().enumerate().filter(|(_, i)| i.state.is_over()).min_by_key(|(_, i)| i.changed).map(|(at, _)| at);
            let Some(at) = oldest else { return Err("The list is full. Set what is over to done or dropped first.".into()) };
            new.items.remove(at);
        }
        *self = new;
        Ok(())
    }

    /// What isn't over, for an agent to read. `is_open`: whether that chat is.
    fn open_ones(&self, is_open: impl Fn(&str) -> bool) -> Option<String> {
        let lines: Vec<String> = self.items.iter().filter(|i| !i.state.is_over()).map(|i| {
            let state = match i.state { State::Doing => "doing", State::Asks => "needs the user", _ => "open" };
            let who = if i.who.is_empty() { "nobody yet" } else { &i.who };
            let note = if i.note.is_empty() { String::new() } else { format!(" ({})", i.note) };
            let gone = i.session.as_deref().filter(|s| !is_open(s)).map(|s| format!(" [its chat isn't open: {s}]")).unwrap_or_default();
            format!("{}. {}: {who}, {state}{note}{gone}", i.id, i.text)
        }).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// What isn't over, and the last ones that are, the newest first.
    fn shown(&self) -> Vec<&Item> {
        let (mut over, mut shown): (Vec<&Item>, Vec<&Item>) = self.items.iter().partition(|i| i.state.is_over());
        over.sort_by_key(|i| std::cmp::Reverse(i.changed));
        shown.extend(over.into_iter().take(MOST_DONE));
        shown
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn file(project: &str) -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts").join("asked").join(format!("{project}.json")))
}

/// Do something with the list of `project`, and keep what changed.
fn with<T>(app: &AppHandle, project: &str, act: impl FnOnce(&mut List) -> T) -> T {
    let all = app.state::<Asked>();
    let mut all = all.0.lock().unwrap();
    let list = all.entry(project.into()).or_insert_with(|| {
        file(project).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    });
    let before = list.clone();
    let done = act(list);
    if *list != before {
        if let Some((file, json)) = file(project).zip(serde_json::to_vec_pretty(list).ok()) {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
            if let Err(e) = crate::store::replace(&file, json) {
                crate::boxlog::log(&format!("asked: not saved: {e}"));
            }
        }
    }
    done
}

/// What is open in `project`, for an agent to read.
pub fn open_ones(app: &AppHandle, project: &str) -> Option<String> {
    with(app, project, |l| l.open_ones(|s| crate::dock::is_listed(app, s)))
}

/// `Asked` in `asked.ts`.
pub fn shown(app: &AppHandle, project: &str) -> Value {
    with(app, project, |l| json!({ "project": project, "items": l.shown() }))
}

/// That of the project that `session` leads, for its chat.
pub fn shown_to(app: &AppHandle, session: &str) -> Option<Value> {
    let project = crate::crew::project_of(app, session)?;
    if with(app, &project, |l| l.items.is_empty()) {
        return None;
    }
    crate::room::leader(app, &project).filter(|(lead, _)| lead == session).map(|_| shown(app, &project))
}

/// The agent of `session` changes the list of its project, or only reads it.
pub fn change(app: &AppHandle, session: &str, items: &[AskedItem]) -> Result<String, String> {
    let project = crate::crew::project_of(app, session).ok_or("Mouse Alerts doesn't know your project yet. Try again in your next turn.")?;
    let me = crate::room::names(app, &project, session).0.remove(session).unwrap_or_default();
    with(app, &project, |l| l.change(items, &me, now()))?;
    Ok(open_ones(app, &project).map_or_else(|| "Nothing is open on the list.".into(), |list| format!("Open now:\n{list}")))
}

/// The user ticks one off, or takes it back.
#[tauri::command]
pub fn asked_set(app: AppHandle, project: String, id: u32, state: String) -> Result<(), String> {
    with(&app, &project, |l| l.change(&[AskedItem { id, state: Some(state), ..Default::default() }], "", now()))
}

/// Whether `session` was started for a job that is over.
pub fn is_done(app: &AppHandle, session: &str) -> bool {
    crate::dock::project_of(app, session).is_some_and(|p| with(app, &p, |l| l.items.iter().any(|i| i.session.as_deref() == Some(session) && i.state.is_over())))
}

/// Whether `session` was started for one job in `project`.
pub fn is_errand(app: &AppHandle, project: &str, session: &str) -> bool {
    with(app, project, |l| l.items.iter().any(|i| i.session.as_deref() == Some(session)))
}

/// Start a chat for only `task` in `folder`, which the agent of `by` keeps track of. Returns what to tell that one.
pub async fn start_chat(app: &AppHandle, by: &str, folder: &str, title: &str, task: &str, program: &str) -> Result<String, String> {
    let (title, task) = (short(title, TITLE_CHARS), task.trim());
    if title.is_empty() || task.is_empty() {
        return Err("It needs a title and a task.".into());
    }
    let project = crate::crew::project_of(app, by).ok_or("Mouse Alerts doesn't know your project.")?;
    let lead = crate::room::names(app, &project, by).0.remove(by).unwrap_or_default();
    let folder = crate::crew::root(folder);
    let program = if program.is_empty() { crate::omp::program_of(app, by).to_string() } else { program.into() };
    let session = uuid::Uuid::new_v4().to_string();
    let id = with(app, &project, |l| {
        l.change(&[AskedItem { text: Some(title.clone()), who: Some(title.clone()), state: Some("doing".into()), ..Default::default() }], "", now())?;
        let item = l.items.last_mut().ok_or("The list is full.")?;
        item.session = Some(session.clone());
        Ok::<_, String>(item.id)
    })?;
    let started = async {
        let brief = include_str!("../roles/errand.md").replace("{project}", &project).replace("{lead}", &lead).replace("{id}", &id.to_string());
        let file = crate::roles::write_brief(&session, &brief)?;
        std::fs::write(file.with_extension("role"), json!(["", title]).to_string()).map_err(|e| e.to_string())?; // for the group chat
        crate::omp::start_new(app, &folder, session.clone(), None, &program).await
    }.await;
    if let Err(e) = started {
        with(app, &project, |l| l.items.retain(|i| i.id != id));
        return Err(e);
    }
    let _ = crate::looks::set_chat_look(app.clone(), session.clone(), title.clone(), None);
    let name = crate::room::names(app, &project, &session).0.remove(&session).unwrap_or_else(|| crate::room::as_name(&title));
    crate::room::note(app, &project, &format!("**{name}** is a new chat for one job, which {lead} started."));
    crate::chat::chat_write(app.clone(), session, task.into(), Vec::new()).await.map_err(|e| format!("Its chat is open, but it didn't get the task: {e}"))?;
    Ok(format!("{title} works on it now, in a chat of its own. It is number {id} on the list, and @{name} in the group chat, where its report comes. That work is its own: do none of it here, and don't wait for it."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(text: &str) -> AskedItem {
        AskedItem { text: Some(text.into()), ..Default::default() }
    }

    #[test]
    fn keeps_who_has_what() {
        let mut list = List::default();
        list.change(&[new("Bows  cost\n12"), AskedItem { who: Some("@Shop".into()), state: Some("doing".into()), ..new("Snow") }], "Zone1", 1).unwrap();
        list.change(&[AskedItem { id: 1, who: Some("me".into()), note: Some("after Snow".into()), ..Default::default() }], "Zone1", 2).unwrap();
        assert_eq!(list.open_ones(|_| true).unwrap(), "1. Bows cost 12: Zone1, open (after Snow)\n2. Snow: Shop, doing");
        list.items[1].session = Some("s".into());
        assert!(list.open_ones(|_| false).unwrap().ends_with("[its chat isn't open: s]"));
        list.change(&[AskedItem { id: 1, state: Some("done".into()), ..Default::default() }], "", 3).unwrap();
        assert_eq!(list.shown().iter().map(|i| i.id).collect::<Vec<_>>(), [2, 1]);
        // One that can't be leaves all as it was.
        let before = list.clone();
        for wrong in [AskedItem { id: 9, ..Default::default() }, AskedItem { id: 2, state: Some("soon".into()), ..Default::default() }, new(" ")] {
            assert!(list.change(&[new("x"), wrong], "", 4).is_err());
        }
        assert_eq!(list, before);
    }

    #[test]
    fn a_full_list_forgets_what_is_over() {
        let mut list = List::default();
        for i in 0..MOST as u64 {
            list.change(&[new("x")], "", i).unwrap();
        }
        assert!(list.change(&[new("one more")], "", 999).is_err());
        list.change(&[AskedItem { id: 7, state: Some("dropped".into()), ..Default::default() }], "", 999).unwrap();
        list.change(&[new("one more")], "", 1000).unwrap();
        assert!(list.items.len() == MOST && !list.items.iter().any(|i| i.id == 7) && list.last == MOST as u32 + 1);
    }
}
