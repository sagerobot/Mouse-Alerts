//! Before a new chat takes over from one with an agent that stays, the old one writes down what the new one has to know:
//! only the agent's notes go along. The user can already type meanwhile; the new chat waits for it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use server::transcript::Who;
use tauri::{AppHandle, Manager};

/// A new chat waits no longer than this for the notes.
const LONGEST: Duration = Duration::from_secs(180);
const LOOK: Duration = Duration::from_millis(400);
/// If it wasn't seen working by then, it was done before we looked.
const BEGINS: Duration = Duration::from_secs(15);
/// One that is busy may change its notes in a few steps.
const SETTLES: Duration = Duration::from_secs(3);
/// An agent notes things down right before it ends its turn, so its last words may be this much newer, in seconds.
const LAST_WORDS: u64 = 120;

#[derive(Default)]
pub struct Noting {
    /// By agent, held while it writes.
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Chats whose next answer is only about this.
    quiet: Mutex<HashSet<String>>,
}

/// The agent `session` is with, the chat it goes on with, and its notes.
fn whose(app: &AppHandle, session: &str) -> Option<(String, String, PathBuf)> {
    let pc = crate::pc::current(app);
    if session == crate::pc::RESTING || pc.as_deref() == Some(session) {
        let chat = pc.filter(|chat| crate::omp::has(app, chat))?; // one that has ended stays ended
        return Some((crate::pc::RESTING.into(), chat, crate::pc::notes()?));
    }
    let m = crate::crew::of(app, session)?;
    let (_, notes) = crate::crew::notes_for(app, session)?;
    Some((m.id, m.chat?, notes))
}

fn changed(notes: &Path) -> SystemTime {
    notes.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH)
}

/// Whether something was `said`, by whom and when, that notes from `noted` can't have. Both in seconds since 1970.
fn is_behind(noted: u64, said: impl Iterator<Item = (Who, u64)>) -> bool {
    let (mut user, mut last) = (None, 0);
    for (who, at) in said {
        if who == Who::User {
            user = Some(at);
        }
        last = at;
    }
    user.is_some_and(|user| user > noted || last > noted + LAST_WORDS)
}

fn request(notes: &Path, is_busy: bool) -> String {
    let then = if is_busy {
        "Do that now, before anything else. Then finish what you are doing here: that work stays with this chat, so note that it is under way."
    } else {
        "Do only that: begin no other work and ask nothing. If they have it all already, leave them as they are. Then answer with only a dash (-)."
    };
    format!("I'm about to start a new chat with you, which knows nothing of this one but your notes. Bring them up to date ({}): \
        what is open or half done and where, what was decided and why, and what I want you to remember. Keep what still holds and take out what doesn't. {then}", notes.display())
}

/// Have the agent of `session` write down what its next chat has to know. False if there was nothing to do.
pub async fn save(app: &AppHandle, session: &str) -> Result<bool, String> {
    let Some((agent, chat, notes)) = whose(app, session) else { return Ok(false) };
    let gate = app.state::<Noting>().gates.lock().unwrap().entry(agent).or_default().clone();
    let _turn = gate.lock().await;
    let noted = changed(&notes).duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let is_due = crate::chat::read(app, chat.clone(), move |t, _| {
        is_behind(noted, t.live().iter().filter_map(|i| Some((i.who, crate::boxlog::secs(&i.at)?))))
    }).await.unwrap_or(false);
    if !is_due {
        return Ok(false);
    }
    let is_asking = || !crate::dock::asked(app, &chat).is_empty();
    if is_asking() {
        return Err("It still asks you something in the chat before.".into());
    }
    let session = crate::crew::awake(app, chat.clone()).await?;
    let is_busy = crate::dock::is_listed(app, &session) && !crate::dock::is_idle(app, &session);
    if !is_busy {
        app.state::<Noting>().quiet.lock().unwrap().insert(session.clone());
    }
    let asked = Instant::now();
    let before = changed(&notes);
    crate::room::deliver(app, &session, request(&notes, is_busy), Vec::new()).await.inspect_err(|_| spoken_to(app, &session))?;
    let mut was_seen_working = false;
    loop {
        tokio::time::sleep(LOOK).await;
        if !crate::dock::is_listed(app, &session) {
            return Err("It stopped.".into());
        }
        if is_busy {
            let now = changed(&notes);
            if now != before && now.elapsed().is_ok_and(|age| age > SETTLES) {
                return Ok(true);
            }
        }
        let is_idle = crate::dock::is_idle(app, &session);
        was_seen_working |= !is_idle;
        if is_idle && (was_seen_working || asked.elapsed() > BEGINS) {
            // Also when it left them as they are, so that it isn't asked again for the same.
            if let Ok(file) = std::fs::File::options().append(true).open(&notes) {
                let _ = file.set_modified(SystemTime::now());
            }
            return Ok(true);
        }
        if is_asking() {
            return Err("It asks you something in the chat before.".into());
        }
        if asked.elapsed() > LONGEST {
            return Err("It took too long.".into());
        }
    }
}

/// Wait until the agent of `session` has written its notes, if it is at it.
pub async fn settled(app: &AppHandle, session: &str) {
    let Some((agent, ..)) = whose(app, session) else { return };
    let gate = app.state::<Noting>().gates.lock().unwrap().get(&agent).cloned();
    if let Some(gate) = gate {
        let _ = tokio::time::timeout(LONGEST, gate.lock()).await;
    }
}

/// The turn that `session` just finished was only about its notes.
pub fn is_quiet(app: &AppHandle, session: &str) -> bool {
    app.state::<Noting>().quiet.lock().unwrap().contains(session)
}

/// What `session` says next is for someone.
pub fn spoken_to(app: &AppHandle, session: &str) {
    app.state::<Noting>().quiet.lock().unwrap().remove(session);
}

/// The user goes on to a new chat with the agent of `session`. True once its notes are up to date, false if they were.
#[tauri::command]
pub async fn save_notes(app: AppHandle, session: String) -> Result<bool, String> {
    let saved = save(&app, &session).await;
    if let Err(e) = &saved {
        crate::boxlog::log(&format!("notes: not saved: {e}"));
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_notes_cant_have_makes_them_old() {
        let behind = |noted, said: &[(Who, u64)]| is_behind(noted, said.iter().copied());
        assert!(!behind(0, &[]) && !behind(0, &[(Who::Agent, 500)])); // it only said hello
        assert!(behind(0, &[(Who::User, 500)]) && behind(499, &[(Who::User, 500), (Who::Agent, 510)]));
        assert!(!behind(505, &[(Who::User, 500), (Who::Agent, 510)])); // it noted, and then said that it was done
        assert!(behind(505, &[(Who::User, 500), (Who::Step, 4000), (Who::Agent, 4010)])); // it worked on for an hour
    }
}
