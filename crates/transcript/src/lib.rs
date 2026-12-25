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
/// A step shows no more of its input or outcome than this.
const DETAIL_CHARS: usize = 20_000;
/// A sub-agent's assignment is within this much of the start of its file, after the system prompt.
const HEAD: u64 = 512 * 1024;
/// How much to show of what a sub-agent was asked, and of what it said.
const ABOUT_CHARS: usize = 400;
const STEPS_BEFORE: usize = 4;
const MOST_FINISHED: usize = 12;

mod past;
pub use past::{title_of, Past, SessionFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Omp,
    Claude,
    /// The chats of these are written down by our own host (`book.rs`), in OMP's form but without going back.
    Antigravity,
    Codex,
    Opencode,
}

/// Those, and their folders.
const OWN: [(Agent, &str); 3] = [(Agent::Antigravity, "antigravity"), (Agent::Codex, "codex"), (Agent::Opencode, "opencode")];

/// Where the agents keep their files.
#[derive(Debug, Clone)]
pub struct Homes {
    /// `~/.omp/agent`
    pub omp: PathBuf,
    /// `~/.claude`
    pub claude: PathBuf,
    /// Those we keep for an agent: a folder for each program.
    pub own: PathBuf,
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
        let mut ours = OWN.iter().map(|(agent, dir)| (*agent, self.own.join(dir).join(&claude)));
        if let Some(found) = ours.find(|(_, f)| f.is_file()) {
            return Some(found);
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
    /// For [`Transcript::step`].
    pub number: usize,
    /// The agent that sent it, when it came to this one as from the user.
    pub by: Option<String>,
    /// Where in the file a step's call is, and its result: the start of the line.
    #[serde(skip)]
    call: Option<(u64, String)>,
    #[serde(skip)]
    result: Option<u64>,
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
    /// The start of what it was asked to do.
    pub task: String,
    /// When it was started, ISO 8601.
    pub since: String,
    /// `None` while it thinks.
    pub now: Option<Step>,
    /// The last thing it said.
    pub said: Option<String>,
    /// The steps before `now`, the last one first.
    pub before: Vec<PastStep>,
    pub todos: Vec<Todo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PastStep {
    pub text: String,
    pub failed: bool,
}

/// A sub-agent that is done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finished {
    pub name: String,
    pub task: String,
    /// The start of what it reported.
    pub said: String,
    /// When, in ms since 1970.
    pub at: u64,
}

/// What stays the same of a sub-agent, and its file.
struct Sub {
    file: Transcript,
    task: String,
    since: String,
}

/// What the AI service still remembers of the conversation. Once that ran out, the next message has all of
/// it read again, at full price.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cache {
    /// When it was last used, ISO 8601, and for how many seconds it is kept from then.
    pub at: String,
    pub lasts: u32,
    pub tokens: u64,
}

/// What a step did exactly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Detail {
    /// What it was given, as text.
    pub input: String,
    /// What came out; `None` while it is at it.
    pub output: Option<String>,
    /// The lines it changed in a file, each with `+`, `-` or a space in front.
    pub diff: Option<String>,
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
    /// The last few of those, the newest first.
    pub finished: Vec<Finished>,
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
    cache: Option<Cache>,
    subs: HashMap<PathBuf, Sub>,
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
    entrypoint: Option<String>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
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
    usage: Option<Usage>,
}

/// The tokens of one answer, as OMP and Claude Code write them.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    #[serde(alias = "input_tokens")]
    input: u64,
    #[serde(alias = "output_tokens")]
    output: u64,
    #[serde(rename = "cacheRead", alias = "cache_read_input_tokens")]
    read: u64,
    #[serde(rename = "cacheWrite", alias = "cache_creation_input_tokens")]
    written: u64,
    /// How long what was written is kept.
    #[serde(rename = "cttl", alias = "cache_creation")]
    kept: Option<Kept>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Kept {
    #[serde(rename = "ephemeral1h", alias = "ephemeral_1h_input_tokens")]
    hour: u64,
    #[serde(rename = "ephemeral5m", alias = "ephemeral_5m_input_tokens")]
    minutes: u64,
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
            tasks: HashMap::new(), making: HashMap::new(), todos_are_old: false, cwd: String::new(), cache: None, subs: HashMap::new(),
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn agent(&self) -> Agent {
        self.agent
    }

    /// The folder the session works in.
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// `None` when the service doesn't say how long it remembers.
    pub fn cache(&self) -> Option<&Cache> {
        self.cache.as_ref()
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
        // Without a terminal, a command of Claude Code is part of the chat, and so is what it puts out.
        if self.agent == Agent::Claude && line.entrypoint.as_deref() == Some("sdk-cli") {
            let content = |raw: Option<&RawValue>| raw.and_then(|c| serde_json::from_str::<Value>(c.get()).ok()).unwrap_or_default();
            if line.kind == "system" {
                if let Some(output) = content(line.content).as_str().and_then(|c| inside(c, "local-command-stdout")) {
                    self.push(Who::Agent, line.timestamp, output, Vec::new());
                }
                return;
            }
            if let Some(command) = content(line.message)["content"].as_str().filter(|_| !line.is_meta).and_then(command) {
                return self.user(line.timestamp, &command, Vec::new());
            }
        }
        match (line.kind.as_str(), line.message) {
            ("message" | "user" | "assistant", Some(message)) if !line.is_meta => {
                if let Ok(message) = serde_json::from_str::<Message>(message.get()) {
                    let pictures = pictures_in(at, raw);
                    self.message(at, line.timestamp, message, pictures, line.tool_use_result);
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

    /// `place` is where the line starts.
    fn message(&mut self, place: u64, at: String, message: Message, pictures: Vec<String>, result: Option<&RawValue>) {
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
                    self.close(place, call, part.is_error, pictures.take().unwrap_or_default());
                }
            }
            "assistant" => {
                if let Some(usage) = message.usage.filter(|u| u.input + u.read + u.written > 0) {
                    let lasts = match usage.kept {
                        Some(Kept { minutes: 1.., .. }) => Some(5 * 60),
                        Some(Kept { hour: 1.., .. }) => Some(60 * 60),
                        _ => self.cache.as_ref().map(|c| c.lasts),
                    };
                    self.cache = lasts.filter(|_| usage.read + usage.written > 0)
                        .map(|lasts| Cache { at: at.clone(), lasts, tokens: usage.input + usage.read + usage.written + usage.output });
                }
                if message.id.is_none() || message.id != self.message {
                    self.open.clear(); // whatever had no result by now won't get one
                    self.message = message.id;
                }
                for part in parts {
                    match (part.kind.as_str(), part.text, part.name) {
                        ("text", Some(text), _) if !matches!(text.trim(), "" | NOTHING_TO_SAY) => self.push(Who::Agent, at.clone(), text, Vec::new()),
                        ("toolCall" | "tool_use", _, Some(tool)) => {
                            let args = part.arguments.unwrap_or_default();
                            let call = part.id.unwrap_or_default();
                            self.plan(&call, &tool, &args);
                            self.open.push((call.clone(), self.items.len()));
                            self.push(Who::Step, at.clone(), describe(&tool, &args, part.intent), Vec::new());
                            self.items.last_mut().unwrap().call = Some((place, call));
                        }
                        _ => {}
                    }
                }
            }
            "toolResult" => {
                if let Some(phases) = message.details.filter(|_| message.tool_name == "todo").and_then(|d| serde_json::from_str::<Phases>(d.get()).ok()) {
                    self.set_phases(phases);
                }
                self.close(place, &message.tool_call_id.unwrap_or_default(), message.is_error, pictures);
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
        match from_agent(&text) {
            Some((name, words)) => {
                self.push(Who::User, at, words.into(), pictures);
                self.items.last_mut().unwrap().by = Some(name.into());
            }
            None => self.push(Who::User, at, text, pictures),
        }
    }

    fn push(&mut self, who: Who, at: String, text: String, pictures: Vec<String>) {
        let number = self.items.len();
        self.items.push(Item { who, at, text, pictures, failed: false, number, by: None, call: None, result: None, version: self.version });
    }

    /// The step that made `call` is over; the line that says so starts at `at`.
    fn close(&mut self, at: u64, call: &str, failed: bool, pictures: Vec<String>) {
        let Some(place) = self.open.iter().position(|(id, _)| id == call) else { return };
        let item = &mut self.items[self.open.remove(place).1];
        item.failed = failed;
        item.result = Some(at);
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
        let line = self.line_at(at.parse().ok()?)?;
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

    fn line_at(&self, at: u64) -> Option<Value> {
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut line = Vec::new();
        io::BufRead::read_until(&mut io::BufReader::new(file), b'\n', &mut line).ok()?;
        serde_json::from_slice(&line).ok()
    }

    /// What step `number` did exactly.
    pub fn step(&self, number: usize) -> Option<Detail> {
        let item = self.items.get(number)?;
        let (at, call) = item.call.as_ref()?;
        let line = self.line_at(*at)?;
        let part = line["message"]["content"].as_array()?.iter().find(|p| p["id"] == call.as_str())?;
        let args = if part["arguments"].is_null() { &part["input"] } else { &part["arguments"] };
        let result = item.result.and_then(|at| self.line_at(at));
        let output = result.as_ref().map(|line| {
            let content = &line["message"]["content"];
            // Claude Code puts the results of several calls in one message.
            let own = content.as_array().and_then(|all| all.iter().find(|p| p["tool_use_id"] == call.as_str()));
            clip(words(own.map_or(content, |p| &p["content"])))
        });
        let diff = result.as_ref().and_then(|line| line["message"]["details"]["diff"].as_str()).filter(|d| !d.is_empty());
        Some(Detail { input: clip(given(args)), output, diff: diff.map(|d| clip(d.to_string())) })
    }

    fn now(&self) -> Option<Step> {
        self.open.last().map(|(_, i)| Step { text: self.items[*i].text.clone(), at: self.items[*i].at.clone() })
    }

    /// What it is up to. Its process started at `started`: sub-agents of an earlier one are not at work.
    pub fn glimpse(&mut self, started: SystemTime) -> Glimpse {
        let (agents, agents_done, finished) = self.sub_agents(started);
        let is_over = self.todos.iter().all(|t| matches!(t.progress, Progress::Done | Progress::Dropped));
        Glimpse {
            now: self.now(),
            said: self.said().map(str::to_string),
            todos: if is_over && self.todos_are_old { Vec::new() } else { self.todos.clone() },
            agents,
            agents_done,
            finished,
        }
    }

    /// The last thing it said since the user spoke.
    fn said(&self) -> Option<&str> {
        self.items.iter().rev().take_while(|i| i.who != Who::User || i.by.is_some()).find(|i| i.who == Who::Agent).map(|i| i.text.as_str())
    }

    /// The files and names of the sub-agents at work, and of those that are done, with when that was.
    #[allow(clippy::type_complexity)]
    fn subs_since(&self, started: SystemTime) -> (Vec<(PathBuf, String)>, Vec<(SystemTime, PathBuf, String)>) {
        let folder = self.path.with_extension("");
        let folder = if self.agent == Agent::Claude { folder.join("subagents") } else { folder };
        let (mut at_work, mut done) = (Vec::new(), Vec::new());
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|f| f.extension().is_some_and(|e| e == "jsonl") && f.file_stem().is_some_and(|n| n != "changes")).collect();
        files.sort();
        for file in files {
            let Some(touched) = modified(&file) else { continue };
            if touched < started {
                continue;
            }
            let (name, is_done) = match self.agent {
                Agent::Claude => {
                    let (name, is_done) = about_claude_sub(&file.with_extension("meta.json"));
                    (name.unwrap_or_else(|| "Helper".into()), is_done)
                }
                // Its report is written when it is done; it can be put to work again after that.
                Agent::Omp | Agent::Antigravity | Agent::Codex | Agent::Opencode => {
                    let reported = modified(&file.with_extension("md"));
                    (spaced(&file.file_stem().unwrap_or_default().to_string_lossy()),
                     reported.is_some_and(|r| touched < r + Duration::from_secs(2)) || has_exited(&file))
                }
            };
            if is_done {
                done.push((touched, file, name));
            } else {
                at_work.push((file, name));
            }
        }
        (at_work, done)
    }

    fn sub_agents(&mut self, started: SystemTime) -> (Vec<SubAgent>, usize, Vec<Finished>) {
        let (files, mut done) = self.subs_since(started);
        let mut at_work = Vec::new();
        for (file, name) in files {
            let sub = self.sub(file);
            if sub.file.update().is_ok() {
                let t = &sub.file;
                let busy: Vec<usize> = t.open.iter().map(|(_, i)| *i).collect();
                at_work.push(SubAgent {
                    name, task: sub.task.clone(), since: sub.since.clone(), now: t.now(), todos: t.todos.clone(),
                    said: t.said().map(about),
                    before: t.items.iter().enumerate().rev().filter(|(i, item)| item.who == Who::Step && !busy.contains(i))
                        .take(STEPS_BEFORE).map(|(_, i)| PastStep { text: i.text.clone(), failed: i.failed }).collect(),
                });
            }
        }
        let count = done.len();
        done.sort_by(|a, b| b.0.cmp(&a.0));
        done.truncate(MOST_FINISHED);
        let finished = done.into_iter().map(|(touched, path, name)| {
            let report = std::fs::read_to_string(path.with_extension("md")).ok().filter(|r| !r.trim().is_empty());
            let sub = self.sub(path);
            let said = report.map(|r| about(&r)).unwrap_or_else(|| {
                let _ = sub.file.update();
                sub.file.said().map(about).unwrap_or_default()
            });
            let at = touched.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            Finished { name, task: sub.task.clone(), said, at }
        }).collect();
        (at_work, count, finished)
    }

    fn sub(&mut self, path: PathBuf) -> &mut Sub {
        let agent = self.agent;
        self.subs.entry(path).or_insert_with_key(|path| {
            let (task, since) = assignment(path);
            Sub { file: Transcript { is_sub: true, ..Transcript::new(agent, path.clone()) }, task, since }
        })
    }
}

/// What a sub-agent of Claude Code is called, and whether it is done, by the file about it.
fn about_claude_sub(file: &Path) -> (Option<String>, bool) {
    let about: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    (about["description"].as_str().or(about["agentType"].as_str()).map(String::from), about["finished"] == true)
}

/// What sub-agent `id` is called in the Claude Code session of `file`: the same as in its [`Glimpse`].
pub fn helper_name(file: &Path, id: &str) -> Option<String> {
    about_claude_sub(&file.with_extension("").join("subagents").join(format!("agent-{id}.meta.json"))).0
}

/// What the sub-agent of `path` was asked to do, and when.
fn assignment(path: &Path) -> (String, String) {
    let mut head = Vec::new();
    let _ = File::open(path).and_then(|f| f.take(HEAD).read_to_end(&mut head));
    let mut since = String::new();
    for line in head.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice::<Value>(l).ok()) {
        if since.is_empty() {
            since = line["timestamp"].as_str().unwrap_or_default().to_string();
        }
        let task = match line["type"].as_str().unwrap_or_default() {
            "session_init" => line["task"].as_str().unwrap_or_default().to_string(),
            "user" | "message" if line["message"]["role"] == "user" => typed(&words(&line["message"]["content"])),
            _ => continue,
        };
        if !task.is_empty() {
            return (about(task.strip_prefix("Complete assignment thoroughly:").unwrap_or(&task)), since);
        }
    }
    (String::new(), since)
}

/// The start of a longer text, on one line and without its headings.
fn about(text: &str) -> String {
    let words = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect::<Vec<_>>().join(" ");
    let words = words.replace("**", "").replace('`', "");
    match words.char_indices().nth(ABOUT_CHARS) {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    }
}

fn clip(text: String) -> String {
    match text.char_indices().nth(DETAIL_CHARS) {
        Some((end, _)) => format!("{}\n… and more", &text[..end]),
        None => text,
    }
}

/// The text in a message's `content`.
fn words(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        parts => parts.as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n\n"),
    }
}

/// What a tool was given, to read: the command or code itself, or else a line for each thing.
fn given(args: &Value) -> String {
    let Some(map) = args.as_object() else { return words(args) };
    let main = ["command", "code", "input"].iter().find_map(|k| map.get(*k)?.as_str());
    let rest = map.iter().filter(|(k, v)| !["i", "intent", "description"].contains(&k.as_str()) && v.as_str() != main)
        .map(|(k, v)| format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), str::to_string)));
    main.map(str::to_string).into_iter().chain(rest).collect::<Vec<_>>().join("\n")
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

/// What is between the tags `tag` at the start of `text`, if anything.
fn inside(text: &str, tag: &str) -> Option<String> {
    let (words, _) = text.trim_start().strip_prefix(&format!("<{tag}>"))?.split_once(&format!("</{tag}>"))?;
    Some(words.trim().to_string()).filter(|w| !w.is_empty())
}

/// The command of Claude Code in `text`, as the user typed it.
fn command(text: &str) -> Option<String> {
    let name = inside(text, "command-name")?;
    let given = text.find("<command-args>").and_then(|at| inside(&text[at..], "command-args")).unwrap_or_default();
    Some(format!("{name} {given}").trim_end().to_string())
}

/// What an agent ends its turn with when the user doesn't have to know anything.
pub const NOTHING_TO_SAY: &str = "-";

const FROM: (&str, &str) = ("[Message from ", "]\n\n");
const ABOUT: &str = "\n\n---\n";

/// `text` as another agent gets it from the one called `name`. `about` it: only for the agent, not shown to the user.
pub fn message_from(name: &str, text: &str, about: &str) -> String {
    format!("{}{name}{}{text}{ABOUT}{about}", FROM.0, FROM.1)
}

/// Who wrote it and what, if it is such a message.
pub fn from_agent(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.strip_prefix(FROM.0)?.split_once(FROM.1)?;
    Some((name, rest.rsplit_once(ABOUT)?.0))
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
    if text.starts_with("[Request interrupted by user") {
        return String::new(); // Claude Code's own note of that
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
        ("message_agent", _) => clip(&format!("Writing to {}", arg(&["to"]).unwrap_or("another agent"))),
        _ => clip(&format!("Using {}", name.replace('_', " "))),
    }
}

#[cfg(test)]
mod tests;
