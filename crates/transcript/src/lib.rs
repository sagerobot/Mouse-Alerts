//! Reads what a session has done from the file its agent keeps of it (OMP and Claude Code both write a
//! line of JSON per event), without the agent noticing: the conversation, what it is doing right now,
//! its to-do list and its sub-agents.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;

/// How much of a sub-agent's file to read for what it is doing now.
const TAIL: u64 = 512 * 1024;
/// Bytes before the place we stopped, to notice that the file was rewritten.
const CHECK: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Omp,
    Claude,
}

/// Where the agents keep their files.
#[derive(Debug, Clone)]
pub struct Homes {
    /// `~/.omp/agent`
    pub omp: PathBuf,
    /// `~/.claude`
    pub claude: PathBuf,
}

impl Homes {
    /// The file of `session`, once its agent has made one.
    pub fn find(&self, session: &str) -> Option<(Agent, PathBuf)> {
        if session.is_empty() || !session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return None;
        }
        let folders = |of: PathBuf| std::fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path());
        let claude = format!("{session}.jsonl");
        if let Some(file) = folders(self.claude.join("projects")).map(|dir| dir.join(&claude)).find(|f| f.is_file()) {
            return Some((Agent::Claude, file));
        }
        let omp = format!("_{session}.jsonl");
        folders(self.omp.join("sessions")).flat_map(folders)
            .find(|f| f.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&omp)))
            .map(|file| (Agent::Omp, file))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    User,
    Agent,
    /// Something the agent did.
    Step,
}

/// One thing in the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub who: Who,
    /// ISO 8601.
    pub at: String,
    /// Markdown when an agent said it; a few words for a step.
    pub text: String,
    /// For [`Transcript::picture`], or files on this PC.
    pub pictures: Vec<String>,
    /// A step that went wrong.
    pub failed: bool,
    /// [`Transcript::version`] when it last changed.
    #[serde(skip)]
    version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Todo,
    Doing,
    Done,
    Dropped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Todo {
    pub text: String,
    pub progress: Progress,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub text: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubAgent {
    pub name: String,
    /// `None` while it thinks.
    pub now: Option<Step>,
}

/// What a session is up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Glimpse {
    pub now: Option<Step>,
    /// The last thing it said.
    pub said: Option<String>,
    pub todos: Vec<Todo>,
    /// The ones at work.
    pub agents: Vec<SubAgent>,
    pub agents_done: usize,
}

struct Entry {
    parent: Option<usize>,
    /// Range in `items`.
    items: (usize, usize),
}

pub struct Transcript {
    agent: Agent,
    path: PathBuf,
    /// A sub-agent's own file.
    is_sub: bool,
    read: u64,
    check: Vec<u8>,
    version: u64,
    /// The version when what was shown before stopped being right.
    rewritten: u64,
    entries: Vec<Entry>,
    ids: HashMap<String, usize>,
    items: Vec<Item>,
    /// The item of each step that has no result yet, oldest first.
    open: Vec<(String, usize)>,
    /// Claude Code writes a message as several lines.
    message: Option<String>,
    todos: Vec<Todo>,
    /// Claude Code numbers its tasks; the place of each in `todos`.
    tasks: HashMap<String, usize>,
    /// The ones it is making, by call.
    making: HashMap<String, String>,
    /// The user has said something since the list last changed.
    todos_are_old: bool,
    cwd: String,
    subs: HashMap<PathBuf, Transcript>,
}

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(alias = "uuid")]
    id: Option<String>,
    #[serde(rename = "parentId", alias = "parentUuid")]
    parent: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(borrow)]
    message: Option<&'a RawValue>,
    cwd: Option<String>,
    #[serde(default, rename = "isSidechain")]
    is_sidechain: bool,
    #[serde(default, rename = "isMeta")]
    is_meta: bool,
    #[serde(borrow, rename = "toolUseResult")]
    tool_use_result: Option<&'a RawValue>,
    #[serde(rename = "customType")]
    custom_type: Option<String>,
    #[serde(borrow)]
    data: Option<&'a RawValue>,
    #[serde(borrow)]
    attachment: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(default)]
    role: String,
    id: Option<String>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
    #[serde(rename = "toolCallId")]
    tool_call_id: Option<String>,
    #[serde(default, rename = "toolName")]
    tool_name: String,
    #[serde(default, rename = "isError")]
    is_error: bool,
    #[serde(borrow)]
    details: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    id: Option<String>,
    name: Option<String>,
    #[serde(alias = "input")]
    arguments: Option<Value>,
    intent: Option<String>,
    tool_use_id: Option<String>,
    #[serde(default)]
    is_error: bool,
}

#[derive(Deserialize)]
struct Phases {
    phases: Vec<Phase>,
}

#[derive(Deserialize)]
struct Phase {
    #[serde(default)]
    tasks: Vec<Task>,
}

#[derive(Deserialize)]
struct Task {
    content: String,
    status: String,
}

fn progress(status: &str) -> Progress {
    match status {
        "in_progress" => Progress::Doing,
        "completed" => Progress::Done,
        "abandoned" | "deleted" => Progress::Dropped,
        _ => Progress::Todo,
    }
}

impl Transcript {
    pub fn new(agent: Agent, path: PathBuf) -> Self {
        Self {
            agent, path, is_sub: false, read: 0, check: Vec::new(), version: 0, rewritten: 0, entries: Vec::new(),
            ids: HashMap::new(), items: Vec::new(), open: Vec::new(), message: None, todos: Vec::new(),
            tasks: HashMap::new(), making: HashMap::new(), todos_are_old: false, cwd: String::new(), subs: HashMap::new(),
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// The folder the session works in.
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// Read what was added to the file.
    pub fn update(&mut self) -> io::Result<()> {
        let mut file = File::open(&self.path)?;
        let len = file.metadata()?.len();
        if len == self.read {
            return Ok(());
        }
        if self.read > 0 {
            let mut check = vec![0; self.check.len()];
            file.seek(SeekFrom::Start(self.read.saturating_sub(check.len() as u64)))?;
            if len < self.read || file.read_exact(&mut check).is_err() || check != self.check {
                let (version, is_sub) = (self.version + 1, self.is_sub);
                *self = Self { version, rewritten: version, is_sub, ..Self::new(self.agent, self.path.clone()) };
            }
        }
        if self.is_sub && self.read == 0 && len > TAIL {
            self.read = len - TAIL; // lands in the middle of a line, which then doesn't parse
        }
        file.seek(SeekFrom::Start(self.read))?;
        let mut new = Vec::with_capacity((len - self.read) as usize);
        file.take(len - self.read).read_to_end(&mut new)?;
        let Some(end) = new.iter().rposition(|b| *b == b'\n') else { return Ok(()) }; // still being written
        new.truncate(end + 1);
        self.version += 1;
        let mut at = self.read;
        for line in new.split_inclusive(|b| *b == b'\n') {
            if let Some(line) = std::str::from_utf8(line).ok().filter(|l| l.len() > 2) {
                self.line(at, line);
            }
            at += line.len() as u64;
        }
        self.read = at;
        self.check = new[new.len().saturating_sub(CHECK)..].to_vec();
        Ok(())
    }

    fn line(&mut self, at: u64, raw: &str) {
        let Ok(line) = serde_json::from_str::<Line>(raw) else { return };
        if line.is_sidechain && !self.is_sub {
            return;
        }
        if let Some(cwd) = line.cwd {
            self.cwd = cwd;
        }
        let from = self.items.len();
        if let Some(phases) = line.data.filter(|_| line.custom_type.as_deref() == Some("user_todo_edit"))
            .and_then(|d| serde_json::from_str::<Phases>(d.get()).ok())
        {
            self.set_phases(phases);
        }
        match (line.kind.as_str(), line.message) {
            ("message" | "user" | "assistant", Some(message)) if !line.is_meta => {
                if let Ok(message) = serde_json::from_str::<Message>(message.get()) {
                    let pictures = pictures_in(at, raw);
                    self.message(line.timestamp, message, pictures, line.tool_use_result);
                }
            }
            // What the user typed while Claude was at work.
            ("attachment", _) => {
                let queued = line.attachment.and_then(|a| serde_json::from_str::<Value>(a.get()).ok())
                    .filter(|a| a["type"] == "queued_command" && a["commandMode"] == "prompt");
                let said = queued.map(|a| match &a["prompt"] {
                    Value::String(text) => text.clone(),
                    parts => parts.as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect(),
                });
                if let Some(text) = said {
                    self.user(line.timestamp, &text, pictures_in(at, raw));
                }
            }
            _ => {}
        }
        // OMP can go back to an earlier point and on from there; then its last line is on the live branch.
        if self.agent == Agent::Omp {
            let Some(id) = line.id else { return };
            let parent = line.parent.and_then(|p| self.ids.get(&p).copied());
            if parent.map_or(0, |p| p + 1) != self.entries.len() {
                self.rewritten = self.version;
            }
            self.ids.insert(id, self.entries.len());
            self.entries.push(Entry { parent, items: (from, self.items.len()) });
        }
    }

    fn message(&mut self, at: String, message: Message, pictures: Vec<String>, result: Option<&RawValue>) {
        let content = message.content.map_or("null", |c| c.get());
        let parts: Vec<Part> = if content.starts_with('"') {
            let text = serde_json::from_str(content).ok();
            vec![Part { kind: "text".into(), text, id: None, name: None, arguments: None, intent: None, tool_use_id: None, is_error: false }]
        } else {
            serde_json::from_str(content).unwrap_or_default()
        };
        let text = || parts.iter().filter(|p| p.kind == "text").filter_map(|p| p.text.as_deref()).collect::<Vec<_>>().join("\n\n");
        match message.role.as_str() {
            "user" => {
                let results: Vec<&Part> = parts.iter().filter(|p| p.kind == "tool_result").collect();
                if results.is_empty() {
                    return self.user(at, &text(), pictures);
                }
                let mut pictures = Some(pictures);
                for part in results {
                    let call = part.tool_use_id.as_deref().unwrap_or_default();
                    self.task_made(call, result);
                    self.close(call, part.is_error, pictures.take().unwrap_or_default());
                }
            }
            "assistant" => {
                if message.id.is_none() || message.id != self.message {
                    self.open.clear(); // whatever had no result by now won't get one
                    self.message = message.id;
                }
                for part in parts {
                    match (part.kind.as_str(), part.text, part.name) {
                        ("text", Some(text), _) if !text.trim().is_empty() => self.push(Who::Agent, at.clone(), text, Vec::new()),
                        ("toolCall" | "tool_use", _, Some(tool)) => {
                            let args = part.arguments.unwrap_or_default();
                            let call = part.id.unwrap_or_default();
                            self.plan(&call, &tool, &args);
                            self.open.push((call, self.items.len()));
                            self.push(Who::Step, at.clone(), describe(&tool, &args, part.intent), Vec::new());
                        }
                        _ => {}
                    }
                }
            }
            "toolResult" => {
                if let Some(phases) = message.details.filter(|_| message.tool_name == "todo").and_then(|d| serde_json::from_str::<Phases>(d.get()).ok()) {
                    self.set_phases(phases);
                }
                self.close(&message.tool_call_id.unwrap_or_default(), message.is_error, pictures);
            }
            _ => {}
        }
    }

    fn user(&mut self, at: String, text: &str, mut pictures: Vec<String>) {
        /// How `claude-mod` passes a picture on.
        const ATTACHED: &str = "I attached a picture. Open it with the Read tool: ";
        let mut text = typed(text);
        while let Some((before, path)) = text.rsplit_once(ATTACHED).filter(|(_, path)| !path.contains('\n')) {
            pictures.insert(0, path.into());
            text = before.trim_end().into();
        }
        if text.is_empty() && pictures.is_empty() {
            return;
        }
        self.open.clear();
        self.todos_are_old = true;
        self.push(Who::User, at, text, pictures);
    }

    fn push(&mut self, who: Who, at: String, text: String, pictures: Vec<String>) {
        self.items.push(Item { who, at, text, pictures, failed: false, version: self.version });
    }

    /// The step that made `call` is over.
    fn close(&mut self, call: &str, failed: bool, pictures: Vec<String>) {
        let Some(place) = self.open.iter().position(|(id, _)| id == call) else { return };
        let item = &mut self.items[self.open.remove(place).1];
        item.failed = failed;
        item.pictures = pictures;
        item.version = self.version;
    }

    fn set_phases(&mut self, phases: Phases) {
        self.todos = phases.phases.into_iter().flat_map(|p| p.tasks)
            .map(|t| Todo { progress: progress(&t.status), text: t.content }).collect();
        self.todos_are_old = false;
    }

    /// Claude Code makes and changes its to-do list a task at a time.
    fn plan(&mut self, call: &str, tool: &str, args: &Value) {
        let text = |key: &str| args[key].as_str().map(str::to_string);
        match tool {
            "TaskCreate" => {
                self.making.insert(call.into(), text("subject").unwrap_or_default());
            }
            "TaskUpdate" => {
                let place = text("taskId").and_then(|number| self.tasks.get(&number).copied());
                let Some(todo) = place.and_then(|i| self.todos.get_mut(i)) else { return };
                if let Some(status) = text("status") {
                    todo.progress = progress(&status);
                }
                if let Some(subject) = text("subject") {
                    todo.text = subject;
                }
                self.todos_are_old = false;
            }
            _ => {}
        }
    }

    /// `call` may have made a task; its number comes with the result.
    fn task_made(&mut self, call: &str, result: Option<&RawValue>) {
        let Some(text) = self.making.remove(call) else { return };
        let result: Value = result.and_then(|r| serde_json::from_str(r.get()).ok()).unwrap_or_default();
        let Some(number) = result["task"]["id"].as_str() else { return };
        if self.todos.iter().all(|t| matches!(t.progress, Progress::Done | Progress::Dropped)) {
            self.todos.clear(); // a new list
            self.tasks.clear();
        }
        self.tasks.insert(number.into(), self.todos.len());
        self.todos.push(Todo { text, progress: Progress::Todo });
        self.todos_are_old = false;
    }

    /// The conversation as it stands, oldest first: `None` for what is the same as at `since`, unless
    /// all of it has to be read again.
    pub fn conversation(&self, since: u64) -> (bool, Vec<Option<&Item>>) {
        let all = self.is_rewritten(since);
        (all, self.live().into_iter().map(|item| Some(item).filter(|item| all || item.version > since)).collect())
    }

    /// Whether what was there at `since` may no longer be, or be somewhere else.
    pub fn is_rewritten(&self, since: u64) -> bool {
        since < self.rewritten
    }

    /// How much there is, for [`Self::answer_to`].
    pub fn extent(&self) -> usize {
        self.items.len()
    }

    /// The first thing the agent said after it got the user's `text`, which was sent when the extent was `from`.
    pub fn answer_to(&self, text: &str, from: usize) -> Option<&Item> {
        let new = self.items.get(from..)?;
        let asked = new.iter().position(|i| i.who == Who::User && i.text.contains(text.trim()))?;
        new[asked + 1..].iter().find(|i| i.who == Who::Agent)
    }

    /// The conversation as it stands, oldest first.
    pub fn live(&self) -> Vec<&Item> {
        let mut live: Vec<usize> = Vec::new();
        if self.agent == Agent::Omp {
            let mut next = self.entries.len().checked_sub(1);
            while let Some(entry) = next.map(|i| &self.entries[i]) {
                live.extend((entry.items.0..entry.items.1).rev());
                next = entry.parent;
            }
            live.reverse();
        } else {
            live.extend(0..self.items.len());
        }
        live.into_iter().map(|i| &self.items[i]).collect()
    }

    /// The bytes of a picture in the conversation. `homes` is where OMP keeps them.
    pub fn picture(&self, name: &str, homes: &Homes) -> Option<Vec<u8>> {
        let (at, n) = name.split_once(':')?;
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(at.parse().ok()?)).ok()?;
        let mut line = Vec::new();
        io::BufRead::read_until(&mut io::BufReader::new(file), b'\n', &mut line).ok()?;
        let line: Value = serde_json::from_slice(&line).ok()?;
        let mut found = Vec::new();
        images(&line, &mut found);
        let image = found.get(n.parse::<usize>().ok()?)?;
        let data = image["data"].as_str().or(image["source"]["data"].as_str())?;
        match data.strip_prefix("blob:sha256:") {
            Some(hash) if hash.bytes().all(|b| b.is_ascii_hexdigit()) => std::fs::read(homes.omp.join("blobs").join(hash)).ok(),
            Some(_) => None,
            None => base64::engine::general_purpose::STANDARD.decode(data).ok(),
        }
    }

    fn now(&self) -> Option<Step> {
        self.open.last().map(|(_, i)| Step { text: self.items[*i].text.clone(), at: self.items[*i].at.clone() })
    }

    /// What it is up to. Its process started at `started`: sub-agents of an earlier one are not at work.
    pub fn glimpse(&mut self, started: SystemTime) -> Glimpse {
        let (agents, agents_done) = self.sub_agents(started);
        let is_over = self.todos.iter().all(|t| matches!(t.progress, Progress::Done | Progress::Dropped));
        Glimpse {
            now: self.now(),
            said: self.items.iter().rev().take_while(|i| i.who != Who::User).find(|i| i.who == Who::Agent).map(|i| i.text.clone()),
            todos: if is_over && self.todos_are_old { Vec::new() } else { self.todos.clone() },
            agents,
            agents_done,
        }
    }

    fn sub_agents(&mut self, started: SystemTime) -> (Vec<SubAgent>, usize) {
        let folder = self.path.with_extension("");
        let folder = if self.agent == Agent::Claude { folder.join("subagents") } else { folder };
        let (mut at_work, mut done) = (Vec::new(), 0);
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|f| f.extension().is_some_and(|e| e == "jsonl") && f.file_stem().is_some_and(|n| n != "changes")).collect();
        files.sort();
        for file in files {
            let Some(touched) = modified(&file) else { continue };
            if touched < started {
                continue;
            }
            let sub = self.subs.entry(file.clone())
                .or_insert_with(|| Transcript { is_sub: true, ..Transcript::new(self.agent, file.clone()) });
            let (name, is_done) = match self.agent {
                Agent::Claude => {
                    let about: Value = std::fs::read(file.with_extension("meta.json")).ok()
                        .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                    let name = about["description"].as_str().or(about["agentType"].as_str()).unwrap_or("Helper");
                    (name.to_string(), about["finished"] == true)
                }
                // Its report is written when it is done; it can be put to work again after that.
                Agent::Omp => {
                    let reported = modified(&file.with_extension("md"));
                    (spaced(&file.file_stem().unwrap_or_default().to_string_lossy()),
                     reported.is_some_and(|r| touched < r + Duration::from_secs(2)) || has_exited(&file))
                }
            };
            if is_done {
                done += 1;
            } else if sub.update().is_ok() {
                at_work.push(SubAgent { name, now: sub.now() });
            }
        }
        (at_work, done)
    }
}

fn modified(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|m| m.modified()).ok()
}

/// Whether the last thing in an OMP session's file is that it ended.
fn has_exited(file: &Path) -> bool {
    let last = || {
        let mut file = File::open(file)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(1024)))?;
        let mut end = Vec::new();
        file.read_to_end(&mut end).map(|_| end)
    };
    last().is_ok_and(|end: Vec<u8>| {
        end.trim_ascii_end().rsplit(|b| *b == b'\n').next()
            .is_some_and(|line| String::from_utf8_lossy(line).contains(r#""customType":"session_exit""#))
    })
}

/// `FrostRock2` as `Frost Rock 2`, and `Z1Foundation` as `Z1 Foundation`.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut before = ' ';
    for c in name.chars() {
        if c.is_uppercase() && (before.is_lowercase() || before.is_ascii_digit()) || c.is_ascii_digit() && before.is_lowercase() {
            out.push(' ');
        }
        out.push(if c == '_' || c == '-' { ' ' } else { c });
        before = c;
    }
    out
}

/// What the user typed, without what the agent's program put around it.
fn typed(text: &str) -> String {
    let mut text = text.trim();
    // `<system-reminder>…</system-reminder>` and the like, before the words.
    while let Some((tag, rest)) = text.strip_prefix('<').and_then(|t| t.split_once('>')) {
        let tag = tag.split_whitespace().next().unwrap_or_default();
        if !(tag.contains('-') && tag.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')) {
            break;
        }
        let end = format!("</{tag}>");
        let Some((_, after)) = rest.split_once(&end) else { break };
        text = after.trim_start();
    }
    text.to_string()
}

/// Every picture under `value`, in order.
fn images<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) if map.get("type").is_some_and(|t| t == "image") => found.push(value),
        Value::Object(map) => ["message", "attachment", "prompt", "content"].iter()
            .filter_map(|k| map.get(*k)).for_each(|v| images(v, found)),
        Value::Array(all) => all.iter().for_each(|v| images(v, found)),
        _ => {}
    }
}

fn pictures_in(at: u64, raw: &str) -> Vec<String> {
    if !raw.contains(r#""type":"image""#) {
        return Vec::new();
    }
    let line: Value = serde_json::from_str(raw).unwrap_or_default();
    let mut found = Vec::new();
    images(&line, &mut found);
    (0..found.len()).map(|n| format!("{at}:{n}")).collect()
}

/// What a step is, in a few words: the agent's own if it gave any.
fn describe(tool: &str, args: &Value, intent: Option<String>) -> String {
    let arg = |keys: &[&str]| keys.iter().find_map(|k| args[*k].as_str()).map(str::trim).filter(|s| !s.is_empty());
    let clip = |s: &str| {
        let line = s.lines().next().unwrap_or_default();
        if line.chars().count() > 100 { line.chars().take(99).chain(['…']).collect() } else { line.to_string() }
    };
    if let Some(words) = intent.as_deref().or(arg(&["i", "description", "title"])).filter(|w| !w.trim().is_empty()) {
        return clip(words);
    }
    let name = tool.trim_start_matches('_').rsplit("__").next().unwrap_or(tool);
    let file = arg(&["path", "file_path", "notebook_path"]).map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p));
    match (name.to_ascii_lowercase().as_str(), file) {
        ("read", Some(file)) => clip(&format!("Reading {file}")),
        ("edit" | "write" | "multiedit" | "notebookedit", Some(file)) => clip(&format!("Editing {file}")),
        ("edit", None) => "Editing files".into(),
        ("bash" | "powershell", _) => clip(&format!("Running {}", arg(&["command"]).unwrap_or("a command"))),
        ("grep" | "glob" | "find" | "websearch" | "web_search", _) =>
            clip(&format!("Searching for {}", arg(&["query", "pattern", "path"]).unwrap_or("something"))),
        ("eval", _) => "Running code".into(),
        ("ask" | "askuserquestion", _) => "Asking you a question".into(),
        ("todo" | "todowrite" | "taskcreate" | "taskupdate", _) => "Updating its to-do list".into(),
        ("wait", _) => "Waiting for something to finish".into(),
        ("task" | "agent", _) => "Starting helpers".into(),
        _ => clip(&format!("Using {}", name.replace('_', " "))),
    }
}

#[cfg(test)]
mod tests;
