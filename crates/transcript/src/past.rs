//! The chats of before: every session file the agents kept, and what each was about.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

use crate::{from_agent, modified, typed, words, Agent, Homes, OWN};

/// What it was about is near the start of a file. Claude Code puts its title at the end, again and again.
const HEAD: u64 = 128 * 1024;
const END: u64 = 16 * 1024;
const FIRST_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Past {
    pub agent: Agent,
    pub session: String,
    /// The folder it worked in.
    pub cwd: String,
    /// What the agent called it; may be empty.
    pub title: String,
    /// The start of what the user asked first.
    pub first: String,
    /// When it was last used, in ms since 1970.
    pub at: u64,
}

/// The file of a chat.
pub struct SessionFile {
    pub agent: Agent,
    pub path: PathBuf,
    pub session: String,
    pub at: SystemTime,
}

fn session_of(agent: Agent, path: &Path) -> Option<&str> {
    let name = path.file_stem()?.to_str()?;
    match agent {
        Agent::Omp => Some(name.rsplit_once('_')?.1),
        Agent::Claude | Agent::Antigravity | Agent::Codex | Agent::Opencode => Some(name),
    }
}

impl Homes {
    /// Every chat there is, newest first.
    pub fn files(&self) -> Vec<SessionFile> {
        let folders = |of: PathBuf| std::fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path());
        let omp = folders(self.omp.join("sessions")).flat_map(folders).map(|f| (Agent::Omp, f));
        let claude = folders(self.claude.join("projects")).flat_map(folders).map(|f| (Agent::Claude, f));
        let ours = OWN.iter().flat_map(|(agent, dir)| folders(self.own.join(dir)).map(|f| (*agent, f)));
        let mut files: Vec<SessionFile> = omp.chain(claude).chain(ours)
            .filter(|(_, f)| f.extension().is_some_and(|e| e == "jsonl"))
            .filter_map(|(agent, path)| Some(SessionFile { session: session_of(agent, &path)?.into(), at: modified(&path)?, agent, path })).collect();
        files.sort_by(|a, b| b.at.cmp(&a.at));
        files
    }

    /// The `most` newest chats, newest first. Sessions that were opened but never used are left out.
    pub fn past(&self, most: usize) -> Vec<Past> {
        self.files().into_iter().filter_map(read).take(most).collect()
    }
}

/// What Claude Code calls a chat, which it repeats near the end of its file. A name the user gave goes first.
fn late_title(file: &mut File) -> Option<String> {
    let len = file.metadata().ok()?.len();
    let mut end = Vec::new();
    file.seek(SeekFrom::Start(len.saturating_sub(END))).ok()?;
    file.read_to_end(&mut end).ok()?;
    let lines: Vec<Value> = end.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect();
    newest_title(&lines)
}

/// The title in a file of Claude Code, wherever it is.
pub fn title_of(path: &Path) -> Option<String> {
    use std::io::BufRead;
    let lines = std::io::BufReader::new(File::open(path).ok()?).split(b'\n').map_while(Result::ok);
    // The line starts with that, so the long ones aren't read further.
    let titles: Vec<Value> = lines.filter(|l| l.starts_with(br#"{"type":"custom-title""#) || l.starts_with(br#"{"type":"ai-title""#))
        .filter_map(|l| serde_json::from_slice(&l).ok()).collect();
    newest_title(&titles)
}

fn newest_title(lines: &[Value]) -> Option<String> {
    [("custom-title", "customTitle"), ("ai-title", "aiTitle")].into_iter()
        .find_map(|(kind, key)| lines.iter().rev().find(|l| l["type"] == kind)?[key].as_str().map(String::from))
}

fn read(SessionFile { agent, path, session, at }: SessionFile) -> Option<Past> {
    let mut file = File::open(path).ok()?;
    let mut head = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut head).ok()?;
    let mut past = Past {
        agent, session, cwd: String::new(), title: String::new(), first: String::new(),
        at: at.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64,
    };
    let lines = |bytes: &[u8]| bytes.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice::<Value>(l).ok()).collect::<Vec<_>>();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    for line in lines(&head) {
        if past.cwd.is_empty() {
            past.cwd = text(&line["cwd"]);
        }
        match line["type"].as_str().unwrap_or_default() {
            "title" => past.title = text(&line["title"]),
            "session" if past.title.is_empty() => past.title = text(&line["title"]),
            "ai-title" => past.title = text(&line["aiTitle"]),
            "user" | "message" if past.first.is_empty() && line["message"]["role"] == "user" && line["isMeta"] != true => {
                let said = typed(&words(&line["message"]["content"]));
                let said = from_agent(&said).map_or(said.as_str(), |(_, words)| words);
                past.first = said.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(FIRST_CHARS).collect();
            }
            _ => {}
        }
    }
    if agent == Agent::Claude {
        past.title = late_title(&mut file).unwrap_or(past.title);
    }
    (!past.cwd.is_empty() && !(past.first.is_empty() && past.title.is_empty())).then_some(past)
}
