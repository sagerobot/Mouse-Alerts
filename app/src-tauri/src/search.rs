//! Finds what was said in the chats of before. All of it is read at the first search, which takes some seconds, and
//! kept in memory for as long as the user goes on searching. Nothing of it is written down.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use server::transcript::{Transcript, Who};
use tauri::{AppHandle, Manager};

const KEEP: Duration = Duration::from_secs(10 * 60);
/// While the user types, the chats aren't looked at again each time.
const FRESH: Duration = Duration::from_secs(15);
/// Few, so that the agents' work doesn't notice.
const READERS: usize = 3;
const BEFORE: usize = 50;
const SHOWN: usize = 180;
/// By this much of its start the page finds the message.
const START: usize = 200;

struct Chat {
    session: String,
    at: SystemTime,
    /// What was said, oldest first.
    said: Vec<String>,
}

#[derive(Default)]
struct Chats {
    all: HashMap<PathBuf, Chat>,
    looked: Option<Instant>,
}

#[derive(Default)]
pub struct Search {
    chats: Arc<Mutex<Chats>>,
    searches: AtomicU64,
}

/// Read the chats that are new or went on since.
fn refresh(Chats { all: chats, looked }: &mut Chats, homes: &server::transcript::Homes) {
    if looked.is_some_and(|at| at.elapsed() < FRESH) {
        return;
    }
    let files = homes.files();
    let stale: Vec<_> = files.iter().filter(|f| chats.get(&f.path).is_none_or(|c| c.at != f.at)).collect();
    let next = AtomicUsize::new(0);
    let read = Mutex::new(Vec::new());
    std::thread::scope(|scope| for _ in 0..READERS.min(stale.len()) {
        scope.spawn(|| while let Some(file) = stale.get(next.fetch_add(1, Ordering::Relaxed)) {
            let mut chat = Transcript::new(file.agent, file.path.clone());
            if chat.update().is_err() {
                continue;
            }
            let said = chat.live().into_iter().filter(|i| i.who != Who::Step && !i.text.is_empty()).map(|i| i.text.clone()).collect();
            read.lock().unwrap().push((file.path.clone(), Chat { session: file.session.clone(), at: file.at, said }));
        });
    });
    chats.extend(read.into_inner().unwrap());
    let there: std::collections::HashSet<_> = files.iter().map(|f| &f.path).collect();
    chats.retain(|path, _| there.contains(path));
    *looked = Some(Instant::now());
}

/// The part of `text` around the first of `words`, in one line.
fn part(text: &str, words: &[String]) -> String {
    let small = text.to_lowercase();
    let at = words.iter().filter_map(|w| small.find(w.as_str())).min().unwrap_or(0);
    let from = small[..at].chars().count().saturating_sub(BEFORE);
    let cut: String = text.chars().skip(from).take(SHOWN).collect();
    let line = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    if from > 0 { format!("…{line}") } else { line }
}

/// The newest message with all of `words` in it.
fn found<'a>(said: &'a [String], words: &[String]) -> Option<&'a String> {
    said.iter().rev().find(|text| {
        let small = text.to_lowercase();
        words.iter().all(|w| small.contains(w.as_str()))
    })
}

/// The chats in which someone said all words of `query` at once: `Hit` in `home.ts`. Without any it only gets ready.
#[tauri::command]
pub async fn search_chats(app: AppHandle, query: String) -> Result<Vec<Value>, String> {
    let search = app.state::<Search>();
    let mine = search.searches.fetch_add(1, Ordering::Relaxed) + 1;
    let chats = search.chats.clone();
    let hits = tauri::async_runtime::spawn_blocking(move || {
        let homes = crate::chat::homes().ok_or("no home folder")?;
        let mut chats = chats.lock().unwrap();
        refresh(&mut chats, &homes);
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        Ok(chats.all.values().filter_map(|chat| found(&chat.said, &words).map(|text| json!({
            "session": chat.session, "part": part(text, &words), "start": text.chars().take(START).collect::<String>(),
        }))).collect())
    }).await.map_err(|e| e.to_string())?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(KEEP).await;
        let search = app.state::<Search>();
        if search.searches.load(Ordering::Relaxed) == mine {
            *search.chats.lock().unwrap() = Chats::default();
        }
    });
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_newest_message_with_every_word() {
        let said = ["The DRAGON egg is blue", "an egg", "Zwölf Drachen, ein dragon und ein Egg"].map(String::from);
        let words = |q: &str| q.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(found(&said, &words("dragon egg")), Some(&said[2]));
        assert_eq!(found(&said, &words("dragon blue")), Some(&said[0]));
        assert_eq!(found(&said, &words("egg green")), None);
        let long = format!("{}İ the\nneedle is here {}", "ä ".repeat(200), "x".repeat(500));
        let shown = part(&long, &words("needle"));
        assert!(shown.starts_with('…') && shown.contains("the needle is here") && shown.chars().count() <= SHOWN + 1, "{shown}");
    }
}
