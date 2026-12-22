//! Which files the agents of a project change, for the list in their group chat (`who.ts`). One that wants to change
//! what another is still changing is told so, once: its add-on asks before each change.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};
use server::roster::Doing;
use tauri::{AppHandle, Manager};

/// A file that one agent changed, or wanted to.
struct Entry {
    path: String,
    /// Since it last began to work, like the next.
    wants: bool,
    has_changed: bool,
    /// Whose work on it it was told of. Kept until they begin something new, as the user may have it go on anyway.
    warned: Vec<String>,
}

#[derive(Default)]
struct Files {
    by: HashMap<String, Vec<Entry>>,
}

impl Files {
    /// `session` is about to change `paths`. Returns those that one of `busy` changed too, with who, if it wasn't told
    /// before: then it shouldn't go on yet.
    fn change(&mut self, session: &str, paths: Vec<String>, busy: &[String]) -> Vec<(String, String)> {
        let mut clashes = Vec::new();
        for path in &paths {
            self.entry(session, path).wants = true;
            let holder = busy.iter().find(|other| *other != session && self.of(other).any(|e| e.has_changed && e.path.eq_ignore_ascii_case(path)));
            if let Some(holder) = holder {
                let entry = self.entry(session, path);
                if !entry.warned.contains(holder) {
                    entry.warned.push(holder.clone());
                    clashes.push((path.clone(), holder.clone()));
                }
            }
        }
        if clashes.is_empty() {
            for path in &paths {
                self.entry(session, path).has_changed = true;
            }
        }
        clashes
    }

    fn begins(&mut self, session: &str) {
        for entry in self.by.values_mut().flatten() {
            entry.warned.retain(|holder| holder != session);
        }
        if let Some(own) = self.by.get_mut(session) {
            own.retain_mut(|e| {
                (e.wants, e.has_changed) = (false, false);
                !e.warned.is_empty()
            });
        }
    }

    fn of(&self, session: &str) -> impl Iterator<Item = &Entry> {
        self.by.get(session).into_iter().flatten()
    }

    fn entry(&mut self, session: &str, path: &str) -> &mut Entry {
        let own = self.by.entry(session.into()).or_default();
        let at = own.iter().position(|e| e.path.eq_ignore_ascii_case(path)).unwrap_or_else(|| {
            own.push(Entry { path: path.into(), wants: false, has_changed: false, warned: Vec::new() });
            own.len() - 1
        });
        &mut own[at]
    }

    /// What `session` changed, in the order it began with them.
    fn changed(&self, session: &str) -> Vec<&str> {
        self.of(session).filter(|e| e.has_changed).map(|e| e.path.as_str()).collect()
    }

    /// The files that more than one of `busy` changes or wants to, with who.
    fn shared<'a>(&'a self, busy: &'a [String]) -> Vec<(&'a str, Vec<&'a str>)> {
        let mut found: Vec<(&str, Vec<&str>)> = Vec::new();
        for session in busy {
            for entry in self.of(session).filter(|e| e.wants) {
                match found.iter_mut().find(|(path, _)| path.eq_ignore_ascii_case(&entry.path)) {
                    Some((_, who)) => who.push(session),
                    None => found.push((&entry.path, vec![session])),
                }
            }
        }
        found.retain(|(_, who)| who.len() > 1);
        found
    }
}

#[derive(Default)]
pub struct Changes(Mutex<Files>);

/// Those that are in the middle of something.
fn busy(app: &AppHandle, project: &str) -> Vec<String> {
    crate::dock::of_project(app, project).into_iter()
        .filter(|(.., doing)| matches!(doing, Doing::Working | Doing::Asking)).map(|(session, ..)| session).collect()
}

/// The agent `session`, or one that helps the agent in process `pid`, is about to change `paths` in its project.
/// Returns why it shouldn't yet.
pub fn change(app: &AppHandle, session: &str, pid: u32, paths: Vec<String>) -> Option<String> {
    let session = if crate::dock::is_listed(app, session) { session.to_string() } else { crate::dock::in_process(app, &[pid])? };
    let project = crate::dock::project_of(app, &session)?;
    let busy = busy(app, &project);
    let clashes = {
        let changes = app.state::<Changes>();
        let mut files = changes.0.lock().unwrap();
        files.by.retain(|other, _| crate::dock::is_listed(app, other));
        files.change(&session, paths, &busy)
    };
    if clashes.is_empty() {
        return None;
    }
    let (names, has_chat) = crate::room::names(app, &project, &session);
    let name = |of: &String| names.get(of).map_or("another agent", String::as_str);
    let which: Vec<String> = clashes.iter().map(|(path, who)| format!("{path} ({})", name(who))).collect();
    let agree = if has_chat { format!(", or agree on it with @{} through the group_chat tool", name(&clashes[0].1)) } else { String::new() };
    Some(format!(
        "Not changed yet: another agent of this project changed this in work it hasn't finished: {}. Do something else first if you can{agree}. \
         If it can't wait, read the file again and repeat your change: then it goes through.", which.join(", ")
    ))
}

/// `session` begins something new.
pub fn begins(app: &AppHandle, session: &str) {
    app.state::<Changes>().0.lock().unwrap().begins(session);
}

pub fn changed(app: &AppHandle, session: &str) -> Vec<String> {
    app.state::<Changes>().0.lock().unwrap().changed(session).into_iter().map(String::from).collect()
}

/// What more than one agent wants to change now: `Clash` in `chat-ui.ts`.
pub fn clashes(app: &AppHandle, project: &str, names: &HashMap<String, String>) -> Vec<Value> {
    let busy = busy(app, project);
    app.state::<Changes>().0.lock().unwrap().shared(&busy).into_iter().map(|(path, who)| json!({
        "file": path, "who": who.into_iter().map(|s| names.get(s).map_or("Another agent", String::as_str)).collect::<Vec<_>>(),
    })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(all: &[&str]) -> Vec<String> {
        all.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_file_in_work_is_pointed_out_once() {
        let mut f = Files::default();
        let both = paths(&["a", "b"]);
        assert!(f.change("a", paths(&["x.rs", "y.rs"]), &both).is_empty());
        assert!(f.change("a", paths(&["x.rs"]), &both).is_empty()); // its own
        assert_eq!(f.change("b", paths(&["z.rs", "X.rs"]), &both), [("X.rs".to_string(), "a".to_string())]);
        assert!(f.changed("b").is_empty()); // nothing of it went through
        assert_eq!(f.shared(&both), [("x.rs", vec!["a", "b"])]);
        assert!(f.change("b", paths(&["z.rs", "x.rs"]), &both).is_empty());
        assert_eq!(f.changed("b").len(), 2);
        assert_eq!(f.change("a", paths(&["x.rs"]), &both).len(), 1); // now it is b's as well
        assert!(f.change("a", paths(&["x.rs"]), &both).is_empty());
    }

    #[test]
    fn it_goes_through_when_the_user_says_so_later() {
        let mut f = Files::default();
        let both = paths(&["a", "b"]);
        f.change("a", paths(&["x.rs"]), &both);
        assert_eq!(f.change("b", paths(&["x.rs"]), &both).len(), 1);
        f.begins("b"); // it had stopped to ask
        assert!(f.shared(&both).is_empty());
        assert!(f.change("b", paths(&["x.rs"]), &both).is_empty());
        f.begins("a"); // other work: it counts anew
        f.begins("b");
        f.change("a", paths(&["x.rs"]), &both);
        assert_eq!(f.change("b", paths(&["x.rs"]), &both).len(), 1);
    }

    #[test]
    fn what_a_finished_agent_changed_is_free() {
        let mut f = Files::default();
        f.change("a", paths(&["x.rs"]), &paths(&["a", "b"]));
        assert!(f.change("b", paths(&["x.rs"]), &paths(&["b"])).is_empty());
        assert!(f.shared(&paths(&["b"])).is_empty());
        assert_eq!(f.changed("a"), ["x.rs"]); // still told
    }
}
