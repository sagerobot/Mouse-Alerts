//! Writes a chat down in OMP's form, for a program whose own files the app doesn't read.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::kinds::{text, Out};

pub struct Book {
    file: PathBuf,
    /// Counts the turns.
    turn: u64,
}

/// What an earlier run wrote.
pub struct Before {
    /// What the program itself calls this chat.
    pub own: Option<String>,
    pub title: String,
}

impl Book {
    pub fn open(file: &Path) -> (Self, Before) {
        let known = std::fs::read_to_string(file).unwrap_or_default();
        let lines = || known.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let own = lines().next().and_then(|l| l["own"].as_str().map(String::from));
        let title = lines().filter(|l| l["type"] == "title").last().map(|l| text(&l["title"]).to_string()).unwrap_or_default();
        (Self { file: file.into(), turn: 0 }, Before { own, title })
    }

    /// The first line: `key` is what we call the chat.
    pub fn begin(&self, out: &mut Out, key: &str, folder: &str, own: &str) {
        self.keep(out, json!({ "type": "session", "id": key, "cwd": folder, "own": own }));
    }

    pub fn keep(&self, out: &mut Out, mut line: Value) {
        line["timestamp"] = json!(crate::boxlog::utc(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())));
        let write = || {
            std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")))?;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&self.file)?;
            file.write_all(format!("{line}\n").as_bytes())
        };
        if let Err(e) = write() {
            out.tell(json!({ "type": "notice", "level": "error", "message": format!("This chat can't be saved: {e}") }));
        }
    }

    pub fn title(&self, out: &mut Out, title: &str) {
        self.keep(out, json!({ "type": "title", "title": title }));
    }

    /// What the agent says from now on is about something new.
    pub fn next_turn(&mut self) {
        self.turn += 1;
    }

    pub fn user(&self, out: &mut Out, content: &[Value]) {
        self.keep(out, json!({ "type": "message", "message": { "role": "user", "content": content } }));
    }

    /// All of a turn has one id, so that its steps stay open until they are over.
    fn said(&self, out: &mut Out, content: Value) {
        self.keep(out, json!({ "type": "message", "message": { "role": "assistant", "id": format!("turn-{}", self.turn), "content": content } }));
    }

    pub fn words(&self, out: &mut Out, words: &str) {
        self.said(out, json!([{ "type": "text", "text": words }]));
    }

    /// It uses `tool`. `why` is what for, in a few words.
    pub fn step(&self, out: &mut Out, id: &str, tool: &str, args: &Value, why: Option<String>) {
        self.said(out, json!([{ "type": "toolCall", "id": id, "name": tool, "arguments": args, "intent": why }]));
    }

    /// That step is over.
    pub fn result(&self, out: &mut Out, id: &str, failed: bool, output: &str, diff: &str) {
        self.keep(out, json!({ "type": "message", "message": {
            "role": "toolResult", "toolCallId": id, "isError": failed, "content": [{ "type": "text", "text": output }], "details": { "diff": diff },
        } }));
    }

    pub fn todos(&self, out: &mut Out, tasks: Value) {
        self.keep(out, json!({ "type": "custom", "customType": "user_todo_edit", "data": { "phases": [{ "tasks": tasks }] } }));
    }
}
