# AI Quick Replies Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** LLM-generated contextual reply suggestions in the quick-reply palette (pre-generated at turn end via a local OpenAI-compatible endpoint, LM Studio default), plus the per-project turn cache that fixes the multi-session quick-reply bug, plus a model picker/benchmark (with optional frontier-model judge) in the settings drawer.

**Architecture:** A new `crates/suggest` crate speaks OpenAI-compatible `/chat/completions` + `/models` (reqwest, 15 s timeout) with a pure prompt builder and a tolerant output parser. The Stop hook ships the last two conversation exchanges in a new `protocol::Request.recent_messages` field. The daemon replaces the daemon-wide `last_message` cache with a per-project `TurnStore` (keyed by project, turn-counter staleness, abort-on-supersede); `Presenter::observe` records the turn and spawns background generation. The MB5 palette resolves the foreground VS Code window's project by title, shows rule replies instantly plus cached AI suggestions, and receives late generations live via a `ma://palette-ai` event. The Quick Replies settings drawer gains an AI card (endpoint fields, model dropdown, test connection) and a sequential model benchmark that runs the real pipeline over 5 compiled-in scenarios (+1 real cached exchange), optionally scored by a judge endpoint.

**Tech Stack:** Rust (Cargo workspace: `protocol`, `classify`, `foreground`, `server`, `hook`, **new `suggest`**), Tauri v2 (`app/src-tauri`), TypeScript + Vite + Vitest (`app/src`), `reqwest` 0.12, `wiremock` 0.6 (dev), Win32 via `windows` 0.58.

**Spec:** `docs/superpowers/specs/2026-07-02-ai-quick-replies-design.md`

## Global Constraints

- Windows-only. Default shell is PowerShell 5.1; keep any `.ps1` ASCII-only.
- Build the daemon with the Tauri CLI, never plain cargo: `cd app && npx tauri build --no-bundle`. Stop the running daemon first (`Get-Process app | Stop-Process -Force`) — it locks `target/release/app.exe`. Relaunch with `Start-Process "target\release\app.exe"`.
- The `hook` crate is plain cargo: `cargo build --release -p hook`.
- Config-key casing: **snake_case** in `config.toml` / command args; **camelCase** in `get_*` JSON returned to the frontend.
- One alert/box at a time; the daemon never auto-decides. Best-effort native/AI actions: any failure does nothing user-visible (live path); errors ARE shown in Test connection + benchmark.
- Fixed constants (from the spec — do not add config for these): 4 suggestions max, 80 chars/suggestion, 15 s HTTP timeout, 2 exchanges (≤4 messages) context, 2,000 chars/message, temperature 0.4, max_tokens 1200, 8-project cache cap.
- Tests: `cargo test` (repo root); `cd app && npx vitest run`; `cd app && npx tsc --noEmit`.
- `windows` crate version is **0.58**; mirror existing handle idioms (`HWND(ptr as *mut core::ffi::c_void)`).
- Never log API keys (log status codes/URLs only).

---

### Task 1: Protocol — `RecentMessage` + `Request.recent_messages`

**Files:**
- Modify: `crates/protocol/src/lib.rs` (Request struct + new struct + tests)
- Modify (compile fixes for the new struct-literal field): `crates/hook/src/main.rs`, `crates/server/src/lib.rs` (tests), `app/src-tauri/src/lib.rs` (`show_test_box`'s `Request` literal — search `Request {`)

**Interfaces:**
- Produces: `protocol::RecentMessage { pub role: String, pub text: String }` (derives `Debug, Clone, PartialEq, Eq, Serialize, Deserialize`); `protocol::Request.recent_messages: Vec<RecentMessage>` with `#[serde(default)]`.

- [ ] **Step 1: Write the failing tests** (in `crates/protocol/src/lib.rs` tests module)

```rust
    #[test]
    fn request_defaults_recent_messages_when_absent() {
        let json = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert!(back.recent_messages.is_empty());
    }

    #[test]
    fn recent_messages_round_trip() {
        let mut req = Request {
            kind: RequestKind::Notification, project: "p".into(), project_dir: "d".into(),
            tool: String::new(), summary: "s".into(), detail: String::new(),
            last_message: "done".into(), has_background_tasks: false,
            options: Vec::new(), questions: Vec::new(),
            recent_messages: vec![
                RecentMessage { role: "user".into(), text: "fix the bug".into() },
                RecentMessage { role: "assistant".into(), text: "done — commit?".into() },
            ],
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &req).unwrap();
        let back: Request = read_frame(&mut Cursor::new(buf)).unwrap();
        req.recent_messages[0].role = "user".into();
        assert_eq!(back, req);
        assert_eq!(back.recent_messages.len(), 2);
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p protocol`
Expected: compile FAIL — no `RecentMessage` type / no field `recent_messages`.

- [ ] **Step 3: Implement**

Add below `QuestionSpec` in `crates/protocol/src/lib.rs`:

```rust
/// One recent conversation message (context for AI reply suggestions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentMessage {
    /// "user" or "assistant".
    pub role: String,
    pub text: String,
}
```

Add to `Request` (after `questions`):

```rust
    /// The last ~2 exchanges (up to 4 user/assistant messages, oldest first), populated by the
    /// Stop hook for AI reply suggestions. `#[serde(default)]` so older frames deserialize.
    #[serde(default)]
    pub recent_messages: Vec<RecentMessage>,
```

Then add `recent_messages: Vec::new(),` to every existing `Request { ... }` literal: the protocol tests, `crates/hook/src/main.rs` (`parse_hook_input`, `stop_notification`), `crates/server/src/lib.rs` test literals, and `app/src-tauri/src/lib.rs` (`show_test_box`).

- [ ] **Step 4: Run to verify pass**

Run: `cargo test`
Expected: PASS (whole workspace — confirms all literals fixed).

- [ ] **Step 5: Commit**

```bash
git add -A crates app/src-tauri/src/lib.rs
git commit -m "feat(protocol): add recent_messages context field to Request"
```

---

### Task 2: Hook — extract the last two exchanges from the transcript

**Files:**
- Modify: `crates/hook/src/main.rs`

**Interfaces:**
- Consumes: `protocol::RecentMessage` (Task 1).
- Produces (crate-private, wired into `stop_notification`): `extract_recent_messages(jsonl: &str) -> Vec<protocol::RecentMessage>`; `tail_chars(s: &str, max: usize) -> String`; `read_recent_messages(v: &Value) -> Vec<protocol::RecentMessage>`.

- [ ] **Step 1: Write the failing tests** (hook tests module)

```rust
    #[test]
    fn extract_recent_messages_takes_last_four_in_order() {
        let jsonl = concat!(
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"m1"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m2"}]}}"#, "\n",
            r#"{"type":"user","message":{"role":"user","content":"m3 plain string"}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m4"}]}}"#, "\n",
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"m5"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"m6"}]}}"#, "\n",
        );
        let msgs = extract_recent_messages(jsonl);
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0].text, "m3 plain string"); // plain-string user content works
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[3].text, "m6");
    }

    #[test]
    fn extract_recent_messages_skips_non_text_and_unparseable_lines() {
        let jsonl = concat!(
            "not json\n",
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"x"}]}}"#, "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"only me"}]}}"#, "\n",
        );
        let msgs = extract_recent_messages(jsonl);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].text, "only me");
    }

    #[test]
    fn recent_messages_truncate_keeping_the_tail() {
        assert_eq!(tail_chars("abcdef", 4), "cdef");
        assert_eq!(tail_chars("abc", 4), "abc");
        let long = "x".repeat(3000);
        let jsonl = format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"{long}"}}]}}}}"#
        );
        let msgs = extract_recent_messages(&jsonl);
        assert_eq!(msgs[0].text.chars().count(), 2000);
    }

    #[test]
    fn read_recent_messages_falls_back_to_last_assistant_field() {
        // No transcript_path -> use last_assistant_message as a single assistant message.
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "over to you" });
        let msgs = read_recent_messages(&v);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].role, "assistant");
        assert_eq!(msgs[0].text, "over to you");
    }

    #[test]
    fn stop_notification_carries_recent_messages() {
        let v = json!({ "hook_event_name": "Stop", "cwd": "/p", "last_assistant_message": "pick 1 or 2" });
        let req = stop_notification(&v);
        assert_eq!(req.recent_messages.len(), 1);
        assert_eq!(req.recent_messages[0].text, "pick 1 or 2");
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p hook`
Expected: compile FAIL — `extract_recent_messages` / `tail_chars` / `read_recent_messages` not found.

- [ ] **Step 3: Implement** (place near `extract_last_assistant_message`)

```rust
/// Keep the LAST `max` chars of `s` (newest-biased truncation for long messages).
fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { s.chars().skip(n - max).collect() }
}

/// Collect the last up-to-4 user/assistant text messages (≈ two exchanges) from a Claude Code
/// transcript (JSONL), oldest first, each truncated to 2,000 chars keeping the newest end.
/// User `content` can be a plain string or an array of blocks; non-text blocks are skipped.
fn extract_recent_messages(jsonl: &str) -> Vec<protocol::RecentMessage> {
    const MAX_MSGS: usize = 4;
    const MAX_CHARS: usize = 2000;
    let mut msgs: Vec<protocol::RecentMessage> = Vec::new();
    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let role = match v["type"].as_str() {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => continue,
        };
        let content = &v["message"]["content"];
        let text: String = if let Some(s) = content.as_str() {
            s.to_string()
        } else if let Some(arr) = content.as_array() {
            arr.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("")
        } else {
            String::new()
        };
        if text.is_empty() { continue; }
        msgs.push(protocol::RecentMessage { role: role.into(), text });
    }
    let skip = msgs.len().saturating_sub(MAX_MSGS);
    msgs.into_iter()
        .skip(skip)
        .map(|mut m| { m.text = tail_chars(&m.text, MAX_CHARS); m })
        .collect()
}

/// Context for AI suggestions: prefer the transcript (real exchanges); fall back to the Stop
/// payload's `last_assistant_message` as a single-message context; else empty.
fn read_recent_messages(v: &Value) -> Vec<protocol::RecentMessage> {
    if let Some(path) = v["transcript_path"].as_str() {
        if let Ok(contents) = std::fs::read_to_string(path) {
            let msgs = extract_recent_messages(&contents);
            if !msgs.is_empty() { return msgs; }
        }
    }
    let last = read_last_message(v);
    if last.is_empty() { return Vec::new(); }
    vec![protocol::RecentMessage { role: "assistant".into(), text: last }]
}
```

In `stop_notification`, replace `recent_messages: Vec::new(),` with `recent_messages: read_recent_messages(v),`.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p hook`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/hook/src/main.rs
git commit -m "feat(hook): ship the last two exchanges as recent_messages on Stop"
```

---

### Task 3: Classify — `[quick_reply.ai]` + `[quick_reply.judge]` config

**Files:**
- Modify: `crates/classify/src/lib.rs`

**Interfaces:**
- Produces:
  - `classify::AiConfig { pub enabled: bool, pub base_url: String, pub model: String, pub api_key: String }` — derives `Debug, Clone, PartialEq, Deserialize, Serialize`; defaults `false` / `"http://localhost:1234/v1"` / `""` / `""`.
  - `classify::JudgeConfig { pub base_url: String, pub model: String, pub api_key: String }` — derives `Debug, Clone, PartialEq, Default, Deserialize, Serialize`; all default `""`.
  - `classify::QuickReplyConfig` gains `pub ai: AiConfig` and `pub judge: JudgeConfig` (both `#[serde(default)]`) → TOML `[quick_reply.ai]` / `[quick_reply.judge]`.

- [ ] **Step 1: Write the failing tests**

```rust
    #[test]
    fn ai_config_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.ai.enabled, false);
        assert_eq!(c.quick_reply.ai.base_url, "http://localhost:1234/v1");
        assert_eq!(c.quick_reply.ai.model, "");
        assert_eq!(c.quick_reply.ai.api_key, "");
        assert_eq!(c.quick_reply.judge.base_url, "");

        // Absent from TOML -> defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.ai.enabled, false);
        assert_eq!(from_empty.quick_reply.ai.base_url, "http://localhost:1234/v1");

        // Round-trip preserves values.
        let mut c2 = Config::default();
        c2.quick_reply.ai.enabled = true;
        c2.quick_reply.ai.model = "qwen3-8b".into();
        c2.quick_reply.judge.base_url = "https://example.test/v1".into();
        c2.quick_reply.judge.model = "gemini-2.5-flash".into();
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert!(back.quick_reply.ai.enabled);
        assert_eq!(back.quick_reply.ai.model, "qwen3-8b");
        assert_eq!(back.quick_reply.judge.model, "gemini-2.5-flash");
    }

    #[test]
    fn ai_config_parses_from_toml_tables() {
        let toml = r#"
[quick_reply.ai]
enabled = true
base_url = "http://localhost:11434/v1"
model = "llama3.1"

[quick_reply.judge]
base_url = "https://g.test/v1"
api_key = "sk-x"
"#;
        let c = Config::from_toml(toml).unwrap();
        assert!(c.quick_reply.ai.enabled);
        assert_eq!(c.quick_reply.ai.base_url, "http://localhost:11434/v1");
        assert_eq!(c.quick_reply.judge.api_key, "sk-x");
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p classify`
Expected: compile FAIL — no `ai` field.

- [ ] **Step 3: Implement** (near `QuickReplyConfig`)

```rust
/// The AI-suggestions endpoint (any OpenAI-compatible server; LM Studio by default).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AiConfig {
    #[serde(default = "default_ai_enabled")]
    pub enabled: bool,
    #[serde(default = "default_ai_base_url")]
    pub base_url: String,
    /// Empty = resolve via GET /v1/models (first entry).
    #[serde(default)]
    pub model: String,
    /// Sent as a Bearer token when non-empty. Stored plaintext (documented trade-off).
    #[serde(default)]
    pub api_key: String,
}

fn default_ai_enabled() -> bool { false }
fn default_ai_base_url() -> String { "http://localhost:1234/v1".to_string() }

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: default_ai_enabled(),
            base_url: default_ai_base_url(),
            model: String::new(),
            api_key: String::new(),
        }
    }
}

/// Benchmark-only judge endpoint. Empty base_url = judging unavailable.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct JudgeConfig {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
}
```

Add to `QuickReplyConfig` (after `rule`), and mirror in its `Default` impl (`ai: AiConfig::default(), judge: JudgeConfig::default(),`):

```rust
    /// AI suggestions endpoint. (toml table `[quick_reply.ai]`.)
    #[serde(default)]
    pub ai: AiConfig,
    /// Benchmark judge endpoint. (toml table `[quick_reply.judge]`.)
    #[serde(default)]
    pub judge: JudgeConfig,
```

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p classify`
Expected: PASS. Also run `cargo test` (workspace) — `QuickReplyConfig` literals elsewhere may need the new fields (settings tests build it via `Default`, so likely no changes).

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(classify): [quick_reply.ai] + [quick_reply.judge] endpoint config"
```

---

### Task 4: New crate `crates/suggest` — tolerant output parser

**Files:**
- Create: `crates/suggest/Cargo.toml`, `crates/suggest/src/lib.rs`, `crates/suggest/src/parse.rs`
- Modify: `Cargo.toml` (workspace members)

**Interfaces:**
- Produces: `suggest::parse_suggestions(raw: &str) -> Vec<String>` (public; ≤4 items, ≤80 chars each, deduped case-insensitively, empty vec on garbage). Internal helpers `strip_think`, `first_json_array`, `matching_bracket`.

- [ ] **Step 1: Scaffold the crate**

`crates/suggest/Cargo.toml`:

```toml
[package]
name = "suggest"
edition.workspace = true
version.workspace = true

[dependencies]
protocol = { path = "../protocol" }
serde = { workspace = true }
serde_json = { workspace = true }
reqwest = { version = "0.12", features = ["json"] }

[dev-dependencies]
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
wiremock = "0.6"
```

Workspace `Cargo.toml` members:

```toml
members = ["crates/protocol", "crates/classify", "crates/foreground", "crates/server", "crates/hook", "crates/suggest", "app/src-tauri"]
```

`crates/suggest/src/lib.rs` (starter):

```rust
//! LLM reply-suggestion client: prompt building, OpenAI-compatible HTTP, tolerant parsing.
//! Pure functions (prompt/parse) are unit-tested; the HTTP client is tested against wiremock.

mod parse;
pub use parse::parse_suggestions;
```

- [ ] **Step 2: Write the failing tests** (in `crates/suggest/src/parse.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_bare_json_array() {
        assert_eq!(parse_suggestions(r#"["yes", "no"]"#), vec!["yes", "no"]);
    }

    #[test]
    fn parses_array_inside_markdown_fences_and_prose() {
        let raw = "Here you go:\n```json\n[\"commit it\", \"run tests first\"]\n```\nHope that helps!";
        assert_eq!(parse_suggestions(raw), vec!["commit it", "run tests first"]);
    }

    #[test]
    fn strips_think_blocks_before_scanning() {
        let raw = "<think>[\"not\", \"these\"] reasoning...</think>[\"real answer\"]";
        assert_eq!(parse_suggestions(raw), vec!["real answer"]);
    }

    #[test]
    fn unclosed_think_block_drops_the_tail() {
        assert!(parse_suggestions("<think>[\"a\"]").is_empty());
    }

    #[test]
    fn skips_non_string_elements_and_empties() {
        assert_eq!(parse_suggestions(r#"[1, "ok", null, "", ["nested"], "  go  "]"#), vec!["ok", "go"]);
    }

    #[test]
    fn dedupes_case_insensitively_and_caps_at_four() {
        let raw = r#"["Yes", "yes", "a", "b", "c", "d"]"#;
        assert_eq!(parse_suggestions(raw), vec!["Yes", "a", "b", "c"]);
    }

    #[test]
    fn truncates_each_reply_to_80_chars() {
        let long = "y".repeat(200);
        let raw = format!(r#"["{long}"]"#);
        assert_eq!(parse_suggestions(&raw)[0].chars().count(), 80);
    }

    #[test]
    fn brackets_inside_strings_do_not_confuse_the_scanner() {
        assert_eq!(parse_suggestions(r#"["use arr[0]", "ok"]"#), vec!["use arr[0]", "ok"]);
    }

    #[test]
    fn garbage_returns_empty() {
        assert!(parse_suggestions("Sorry, I can't help with that.").is_empty());
        assert!(parse_suggestions("").is_empty());
        assert!(parse_suggestions("[unclosed").is_empty());
    }
}
```

- [ ] **Step 3: Run to verify failure**

Run: `cargo test -p suggest`
Expected: compile FAIL — `parse_suggestions` not implemented.

- [ ] **Step 4: Implement** (`crates/suggest/src/parse.rs`)

```rust
//! Tolerant extraction of reply suggestions from raw model output.

const MAX_REPLIES: usize = 4;
const MAX_REPLY_CHARS: usize = 80;

/// Extract up to 4 clean reply strings from raw model output: strip `<think>` blocks, find the
/// first parseable JSON array anywhere in the text (fences/prose are skipped naturally), then
/// keep trimmed non-empty strings, truncated to 80 chars, deduped case-insensitively.
pub fn parse_suggestions(raw: &str) -> Vec<String> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let Some(s) = v.as_str() else { continue };
        let s = s.trim();
        if s.is_empty() { continue; }
        let s: String = s.chars().take(MAX_REPLY_CHARS).collect();
        if out.iter().any(|e| e.eq_ignore_ascii_case(&s)) { continue; }
        out.push(s);
        if out.len() == MAX_REPLIES { break; }
    }
    out
}

/// Remove `<think>…</think>` blocks (reasoning models). An unclosed `<think>` drops the tail.
fn strip_think(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        match rest.find("<think>") {
            None => { out.push_str(rest); return out; }
            Some(i) => {
                out.push_str(&rest[..i]);
                match rest[i..].find("</think>") {
                    Some(j) => rest = &rest[i + j + "</think>".len()..],
                    None => return out,
                }
            }
        }
    }
}

/// The first substring that parses as a JSON array. Bracket matching is string- and
/// escape-aware so `"arr[0]"` inside a string cannot unbalance the scan.
fn first_json_array(s: &str) -> Option<Vec<serde_json::Value>> {
    for (i, c) in s.char_indices() {
        if c != '[' { continue; }
        if let Some(end) = matching_bracket(&s[i..]) {
            if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s[i..=i + end]) {
                return Some(v);
            }
        }
    }
    None
}

/// Byte index (within `s`) of the `]` matching the `[` at byte 0; None if unbalanced.
fn matching_bracket(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in s.char_indices() {
        if escape { escape = false; continue; }
        match c {
            '\\' if in_str => escape = true,
            '"' => in_str = !in_str,
            '[' if !in_str => depth += 1,
            ']' if !in_str => { depth -= 1; if depth == 0 { return Some(i); } }
            _ => {}
        }
    }
    None
}
```

- [ ] **Step 5: Run to verify pass**

Run: `cargo test -p suggest`
Expected: PASS (all 9 parser tests).

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml crates/suggest
git commit -m "feat(suggest): new crate with tolerant suggestion parser"
```

---

### Task 5: `suggest` — prompt builder, benchmark scenarios, judge prompt + parser

**Files:**
- Create: `crates/suggest/src/prompt.rs`
- Modify: `crates/suggest/src/lib.rs` (`mod prompt; pub use prompt::*;`), `crates/suggest/src/parse.rs` (add `first_json_object` + `parse_judge`)

**Interfaces:**
- Consumes: `protocol::RecentMessage`.
- Produces:
  - `suggest::SYSTEM_PROMPT: &str`, `suggest::JUDGE_SYSTEM_PROMPT: &str`
  - `suggest::build_user_prompt(exchanges: &[RecentMessage], rule_replies: &[String]) -> String`
  - `suggest::benchmark_scenarios() -> Vec<(&'static str, Vec<RecentMessage>)>` (5 entries)
  - `suggest::build_judge_prompt(results: &[(String, Vec<String>)]) -> String`
  - `suggest::JudgeVerdict { pub avg: f64, pub verdict: String }` (derives `Debug, Clone, PartialEq`)
  - `suggest::parse_judge(raw: &str) -> Option<JudgeVerdict>`

- [ ] **Step 1: Write the failing tests** (in `crates/suggest/src/prompt.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use protocol::RecentMessage;

    fn msg(role: &str, text: &str) -> RecentMessage {
        RecentMessage { role: role.into(), text: text.into() }
    }

    #[test]
    fn user_prompt_contains_transcript_roles_and_texts() {
        let p = build_user_prompt(
            &[msg("user", "fix the login bug"), msg("assistant", "Fixed. Commit?")],
            &["sounds good".into()],
        );
        assert!(p.contains("USER: fix the login bug"));
        assert!(p.contains("ASSISTANT: Fixed. Commit?"));
        assert!(p.contains("sounds good")); // dedup list present
        assert!(p.contains("JSON array"));  // output contract restated
    }

    #[test]
    fn user_prompt_truncates_each_message_to_2000_chars_keeping_tail() {
        let long = format!("{}IMPORTANT-END", "x".repeat(3000));
        let p = build_user_prompt(&[msg("assistant", &long)], &[]);
        assert!(p.contains("IMPORTANT-END"));
        assert!(!p.contains(&"x".repeat(1200))); // the old head is gone
    }

    #[test]
    fn user_prompt_omits_dedup_section_when_no_rule_replies() {
        let p = build_user_prompt(&[msg("assistant", "hi")], &[]);
        assert!(!p.contains("Do not duplicate"));
    }

    #[test]
    fn there_are_five_benchmark_scenarios_each_ending_with_assistant() {
        let s = benchmark_scenarios();
        assert_eq!(s.len(), 5);
        for (name, msgs) in &s {
            assert!(!name.is_empty());
            assert_eq!(msgs.last().unwrap().role, "assistant");
        }
    }

    #[test]
    fn judge_prompt_lists_every_scenario_and_its_suggestions() {
        let p = build_judge_prompt(&[
            ("plan-approval".into(), vec!["approved".into(), "revise section 2".into()]),
        ]);
        assert!(p.contains("plan-approval"));
        assert!(p.contains("revise section 2"));
        assert!(p.contains("scores"));
    }

    #[test]
    fn parse_judge_reads_scores_and_verdict() {
        let raw = "Sure! {\"scores\": [8, 6, 7], \"verdict\": \"solid, a bit generic\"} done";
        let v = parse_judge(raw).unwrap();
        assert!((v.avg - 7.0).abs() < 0.001);
        assert_eq!(v.verdict, "solid, a bit generic");
    }

    #[test]
    fn parse_judge_rejects_garbage_and_empty_scores() {
        assert!(parse_judge("no json here").is_none());
        assert!(parse_judge("{\"scores\": [], \"verdict\": \"x\"}").is_none());
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p suggest`
Expected: compile FAIL.

- [ ] **Step 3: Implement `crates/suggest/src/prompt.rs`**

```rust
//! Prompt construction for suggestion generation, plus benchmark scenarios and judge prompts.

use protocol::RecentMessage;

const MAX_MSG_CHARS: usize = 2000;

/// System prompt for reply suggestions. Few-shots teach the numbered-options / plan-gate /
/// completion-report patterns from real agentic-workflow traffic.
pub const SYSTEM_PROMPT: &str = r#"You suggest replies a developer could click to send to their AI coding agent in a terminal.
Given the tail of their conversation, suggest up to 4 replies the developer plausibly wants to send next.

Rules:
- Each reply is a single short line, at most 80 characters, plain text (no markdown, no surrounding quotes).
- Make the set DIVERSE in intent: roughly one affirm/proceed, one redirect/decline, one that answers the
  specific question asked, one follow-up or refinement. Never suggest four variations of "sounds good".
- When the agent listed numbered options, replies should pick options (a bare number is fine, or a
  number plus a tweak).
- Answer ONLY with a JSON array of strings. No prose before or after.

Examples:

ASSISTANT: Which approach? 1. Subagent-driven 2. Inline execution
Good output: ["1", "2", "1 but review after each task", "explain the tradeoffs first"]

ASSISTANT: The plan is written. Does it look right?
Good output: ["approved, go ahead", "revise section 2 first", "looks right but add tests", "walk me through the risks"]

ASSISTANT: All tests pass. Want me to commit?
Good output: ["commit it", "run the full suite first", "show me the diff", "not yet"]"#;

/// Keep the LAST `max` chars (newest-biased).
fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { s.chars().skip(n - max).collect() }
}

/// The user-role prompt: the transcript tail, the canned replies to avoid duplicating,
/// and the output contract restated.
pub fn build_user_prompt(exchanges: &[RecentMessage], rule_replies: &[String]) -> String {
    let mut p = String::from("Conversation tail:\n\n");
    for m in exchanges {
        let role = if m.role == "user" { "USER" } else { "ASSISTANT" };
        p.push_str(&format!("{role}: {}\n\n", tail_chars(&m.text, MAX_MSG_CHARS)));
    }
    if !rule_replies.is_empty() {
        p.push_str(&format!(
            "The user already has these canned replies on screen. Do not duplicate them: {}\n\n",
            serde_json::to_string(rule_replies).unwrap_or_default()
        ));
    }
    p.push_str("Reply with ONLY a JSON array of up to 4 suggested reply strings.");
    p
}

/// Compiled-in benchmark scenarios (name, conversation tail). Judged/eyeballed by the user;
/// edit here if one ages badly. Each ends with an assistant message (the thing being replied to).
pub fn benchmark_scenarios() -> Vec<(&'static str, Vec<RecentMessage>)> {
    let m = |role: &str, text: &str| RecentMessage { role: role.into(), text: text.into() };
    vec![
        ("numbered-options", vec![
            m("user", "lets figure out how to store the cache"),
            m("assistant", "Which storage approach should we use?\n1. SQLite - robust, adds a dependency\n2. JSON file - simple, no deps\n3. In-memory only - fastest, lost on restart"),
        ]),
        ("plan-approval", vec![
            m("user", "write the implementation plan for the export feature"),
            m("assistant", "Plan written and saved to docs/plans/export.md with 6 tasks covering the CSV writer, the endpoint, and tests. Does it look right before I start?"),
        ]),
        ("spec-review", vec![
            m("user", "ok write that up"),
            m("assistant", "Spec written and committed to docs/specs/dark-mode.md. Please review it and let me know if you want changes before we plan the implementation."),
        ]),
        ("bug-found", vec![
            m("user", "why does the login page hang?"),
            m("assistant", "Found it - the session refresh awaits a fetch that never times out when the API is down. Want me to add a 10s timeout and a retry?"),
        ]),
        ("completion-report", vec![
            m("user", "add the keyboard shortcut for search"),
            m("assistant", "Done. Ctrl+K now opens search, all 42 tests pass, and I updated the README. Want me to commit?"),
        ]),
    ]
}

/// Judge output shape: average score + one-line verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct JudgeVerdict {
    pub avg: f64,
    pub verdict: String,
}

pub const JUDGE_SYSTEM_PROMPT: &str = r#"You evaluate reply suggestions produced by a small model for a developer's click-to-reply palette.
For each scenario you are given the suggestions it produced. Score each scenario 0-10 on: would a
developer actually click one of these? (relevance to the message, brevity, coverage of the options).
Answer ONLY with a JSON object: {"scores": [<one number per scenario, in order>], "verdict": "<one short sentence overall>"}"#;

/// The judge's user prompt: every scenario name + the suggestions the model produced for it.
pub fn build_judge_prompt(results: &[(String, Vec<String>)]) -> String {
    let mut p = String::from("Scenario results to score (return one score per scenario, in order, plus a verdict):\n\n");
    for (name, suggestions) in results {
        p.push_str(&format!(
            "Scenario \"{name}\": {}\n",
            serde_json::to_string(suggestions).unwrap_or_default()
        ));
    }
    p.push_str("\nRemember: answer ONLY with the JSON object {\"scores\": [...], \"verdict\": \"...\"}.");
    p
}
```

In `crates/suggest/src/parse.rs`, add (and re-export `parse_judge` from `lib.rs`; move `JudgeVerdict` import accordingly — `parse.rs` uses `crate::prompt::JudgeVerdict`):

```rust
/// Parse the judge's JSON object (tolerantly: first `{...}` in the text with a non-empty
/// numeric "scores" array and a "verdict" string).
pub fn parse_judge(raw: &str) -> Option<crate::prompt::JudgeVerdict> {
    let cleaned = strip_think(raw);
    let v = first_json_object(&cleaned)?;
    let scores: Vec<f64> = v["scores"].as_array()?
        .iter().filter_map(|s| s.as_f64()).collect();
    if scores.is_empty() { return None; }
    Some(crate::prompt::JudgeVerdict {
        avg: scores.iter().sum::<f64>() / scores.len() as f64,
        verdict: v["verdict"].as_str().unwrap_or("").to_string(),
    })
}

/// The first substring that parses as a JSON object (brace matching, string/escape aware).
fn first_json_object(s: &str) -> Option<serde_json::Value> {
    for (i, c) in s.char_indices() {
        if c != '{' { continue; }
        if let Some(end) = matching_brace(&s[i..]) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s[i..=i + end]) {
                if v.is_object() { return Some(v); }
            }
        }
    }
    None
}

/// Byte index of the `}` matching the `{` at byte 0; None if unbalanced.
fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in s.char_indices() {
        if escape { escape = false; continue; }
        match c {
            '\\' if in_str => escape = true,
            '"' => in_str = !in_str,
            '{' if !in_str => depth += 1,
            '}' if !in_str => { depth -= 1; if depth == 0 { return Some(i); } }
            _ => {}
        }
    }
    None
}
```

Update `crates/suggest/src/lib.rs`:

```rust
mod parse;
mod prompt;
pub use parse::{parse_suggestions, parse_judge};
pub use prompt::*;
```

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p suggest`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/suggest
git commit -m "feat(suggest): prompt builder, benchmark scenarios, judge prompt + parser"
```

---

### Task 6: `suggest` — OpenAI-compatible HTTP client (wiremock-tested)

**Files:**
- Create: `crates/suggest/src/client.rs`, `crates/suggest/tests/client.rs`
- Modify: `crates/suggest/src/lib.rs` (`mod client; pub use client::*;`)

**Interfaces:**
- Produces:
  - `suggest::Endpoint { pub base_url: String, pub model: String, pub api_key: String }` (derives `Debug, Clone`)
  - `suggest::list_models(ep: &Endpoint) -> Result<Vec<String>, String>` (async)
  - `suggest::generate(ep: &Endpoint, exchanges: &[RecentMessage], rule_replies: &[String]) -> Result<Vec<String>, String>` (async; resolves empty `model` via `/models`; `Err` on any failure incl. empty parse)
  - `suggest::judge(ep: &Endpoint, results: &[(String, Vec<String>)]) -> Result<JudgeVerdict, String>` (async)
  - `suggest::chat(ep: &Endpoint, model: &str, system: &str, user: &str) -> Result<String, String>` (async; used by the benchmark for timed raw calls)

- [ ] **Step 1: Write the failing integration tests** (`crates/suggest/tests/client.rs`)

```rust
use protocol::RecentMessage;
use suggest::{generate, judge, list_models, Endpoint};
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn ep(server: &MockServer, model: &str) -> Endpoint {
    Endpoint { base_url: server.uri(), model: model.into(), api_key: String::new() }
}

fn chat_response(content: &str) -> serde_json::Value {
    serde_json::json!({ "choices": [ { "message": { "role": "assistant", "content": content } } ] })
}

#[tokio::test]
async fn generate_happy_path_parses_suggestions() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .and(body_partial_json(serde_json::json!({ "model": "m1", "temperature": 0.4 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(r#"["commit it", "not yet"]"#)))
        .mount(&server).await;
    let out = generate(&ep(&server, "m1"),
        &[RecentMessage { role: "assistant".into(), text: "Want me to commit?".into() }], &[]).await.unwrap();
    assert_eq!(out, vec!["commit it", "not yet"]);
}

#[tokio::test]
async fn generate_resolves_empty_model_via_models_endpoint() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [ { "id": "first-model" }, { "id": "second" } ]
        })))
        .mount(&server).await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .and(body_partial_json(serde_json::json!({ "model": "first-model" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(r#"["ok"]"#)))
        .mount(&server).await;
    let out = generate(&ep(&server, ""),
        &[RecentMessage { role: "assistant".into(), text: "hi".into() }], &[]).await.unwrap();
    assert_eq!(out, vec!["ok"]);
}

#[tokio::test]
async fn generate_maps_http_error_and_unparseable_to_err() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server).await;
    assert!(generate(&ep(&server, "m"), &[], &[]).await.is_err());

    let server2 = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response("no array here")))
        .mount(&server2).await;
    assert!(generate(&ep(&server2, "m"), &[], &[]).await.is_err());
}

#[tokio::test]
async fn connection_refused_is_an_err_not_a_panic() {
    let ep = Endpoint { base_url: "http://127.0.0.1:9".into(), model: "m".into(), api_key: String::new() };
    assert!(generate(&ep, &[], &[]).await.is_err());
}

#[tokio::test]
async fn api_key_is_sent_as_bearer() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/models"))
        .and(header("authorization", "Bearer sk-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": [ { "id": "m" } ] })))
        .mount(&server).await;
    let ep = Endpoint { base_url: server.uri(), model: String::new(), api_key: "sk-test".into() };
    assert_eq!(list_models(&ep).await.unwrap(), vec!["m"]);
}

#[tokio::test]
async fn judge_returns_verdict() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_response(
            r#"{"scores": [8, 6], "verdict": "decent"}"#)))
        .mount(&server).await;
    let v = judge(&ep(&server, "g"), &[("s1".into(), vec!["a".into()]), ("s2".into(), vec!["b".into()])]).await.unwrap();
    assert!((v.avg - 7.0).abs() < 0.001);
    assert_eq!(v.verdict, "decent");
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p suggest`
Expected: compile FAIL — `Endpoint`/`generate`/... not found.

- [ ] **Step 3: Implement `crates/suggest/src/client.rs`**

```rust
//! Async OpenAI-compatible HTTP client (works with LM Studio, Ollama, Gemini's compat endpoint).
//! Best-effort: every failure is an Err(String); callers on the live path log and move on.

use crate::prompt::{build_judge_prompt, build_user_prompt, JudgeVerdict, JUDGE_SYSTEM_PROMPT, SYSTEM_PROMPT};
use protocol::RecentMessage;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

/// One OpenAI-compatible endpoint. Empty `model` = resolve via /models (first entry).
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(TIMEOUT).build().expect("reqwest client")
}

fn auth(req: reqwest::RequestBuilder, ep: &Endpoint) -> reqwest::RequestBuilder {
    if ep.api_key.is_empty() { req } else { req.bearer_auth(&ep.api_key) }
}

fn url(ep: &Endpoint, tail: &str) -> String {
    format!("{}/{tail}", ep.base_url.trim_end_matches('/'))
}

/// GET /models -> model ids, in server order.
pub async fn list_models(ep: &Endpoint) -> Result<Vec<String>, String> {
    let resp = auth(client().get(url(ep, "models")), ep).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("GET /models: HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(v["data"].as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect())
        .unwrap_or_default())
}

async fn resolve_model(ep: &Endpoint) -> Result<String, String> {
    if !ep.model.is_empty() { return Ok(ep.model.clone()); }
    list_models(ep).await?.into_iter().next().ok_or_else(|| "no models available".to_string())
}

/// One chat-completions call; returns the assistant message content verbatim.
pub async fn chat(ep: &Endpoint, model: &str, system: &str, user: &str) -> Result<String, String> {
    let body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user",   "content": user },
        ],
        "temperature": 0.4,
        "max_tokens": 1200,
    });
    let resp = auth(client().post(url(ep, "chat/completions")), ep)
        .json(&body).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("POST /chat/completions: HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    v["choices"][0]["message"]["content"].as_str().map(String::from)
        .ok_or_else(|| "no content in response".to_string())
}

/// The live-path entry point: context + canned replies in, up to 4 suggestions out.
pub async fn generate(ep: &Endpoint, exchanges: &[RecentMessage], rule_replies: &[String]) -> Result<Vec<String>, String> {
    let model = resolve_model(ep).await?;
    let raw = chat(ep, &model, SYSTEM_PROMPT, &build_user_prompt(exchanges, rule_replies)).await?;
    let out = crate::parse_suggestions(&raw);
    if out.is_empty() { Err("no usable suggestions in model output".into()) } else { Ok(out) }
}

/// Benchmark-only: score one model's scenario outputs with the judge endpoint.
pub async fn judge(ep: &Endpoint, results: &[(String, Vec<String>)]) -> Result<JudgeVerdict, String> {
    let model = resolve_model(ep).await?;
    let raw = chat(ep, &model, JUDGE_SYSTEM_PROMPT, &build_judge_prompt(results)).await?;
    crate::parse_judge(&raw).ok_or_else(|| "unparseable judge output".into())
}
```

Update `lib.rs`:

```rust
mod client;
mod parse;
mod prompt;
pub use client::*;
pub use parse::{parse_suggestions, parse_judge};
pub use prompt::*;
```

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p suggest`
Expected: PASS (parser + prompt + 7 client tests).

- [ ] **Step 5: Commit**

```bash
git add crates/suggest
git commit -m "feat(suggest): OpenAI-compatible client (generate/list_models/judge), wiremock-tested"
```

---

### Task 7: Foreground — title→project matcher + `window_title` glue

**Files:**
- Modify: `crates/foreground/src/lib.rs`

**Interfaces:**
- Consumes: existing `title_matches_project`.
- Produces: `foreground::match_project_by_title(title: &str, projects: &[String]) -> Option<String>` (pure; Some iff exactly one non-empty project name appears in the title); `foreground::window_title(hwnd: isize) -> Option<String>` (`#[cfg(windows)]` glue + non-windows stub returning `None`).

- [ ] **Step 1: Write the failing tests**

```rust
    #[test]
    fn match_project_by_title_unique_match_wins() {
        let projects = vec!["Mouse Alerts".to_string(), "other-proj".to_string()];
        assert_eq!(
            match_project_by_title("main.rs - Mouse Alerts - Visual Studio Code", &projects),
            Some("Mouse Alerts".to_string())
        );
    }

    #[test]
    fn match_project_by_title_is_case_insensitive() {
        let projects = vec!["mouse alerts".to_string()];
        assert_eq!(
            match_project_by_title("MOUSE ALERTS - Visual Studio Code", &projects),
            Some("mouse alerts".to_string())
        );
    }

    #[test]
    fn match_project_by_title_none_when_no_or_multiple_matches() {
        let projects = vec!["alpha".to_string(), "alph".to_string()];
        // Both names appear in the title -> ambiguous -> None.
        assert_eq!(match_project_by_title("alpha - Visual Studio Code", &projects), None);
        assert_eq!(match_project_by_title("unrelated window", &projects), None);
        assert_eq!(match_project_by_title("anything", &[]), None);
    }

    #[test]
    fn match_project_by_title_ignores_empty_project_names() {
        let projects = vec![String::new(), "real".to_string()];
        assert_eq!(match_project_by_title("real - VS Code", &projects), Some("real".to_string()));
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p foreground`
Expected: compile FAIL.

- [ ] **Step 3: Implement** (next to `unique_match`)

```rust
/// The single cached project whose name appears (case-insensitively) in `title`. None for
/// zero or 2+ matches — an ambiguous title must fall back rather than guess. Pure → unit-tested.
pub fn match_project_by_title(title: &str, projects: &[String]) -> Option<String> {
    let mut it = projects.iter().filter(|p| !p.is_empty() && title_matches_project(title, p));
    match (it.next(), it.next()) {
        (Some(p), None) => Some(p.clone()),
        _ => None,
    }
}

/// Title of an arbitrary window handle (for resolving which project's VS Code window the
/// quick-reply trigger fired over). Best-effort; `None` on any failure.
#[cfg(windows)]
pub fn window_title(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, &mut buf);
        if n == 0 { return None; }
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

#[cfg(not(windows))]
pub fn window_title(_hwnd: isize) -> Option<String> { None }
```

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p foreground`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): title->project matcher + window_title helper"
```

---

### Task 8: Per-project `TurnStore` (the multi-session fix, data layer)

**Files:**
- Create: `app/src-tauri/src/turn_cache.rs`
- Modify: `app/src-tauri/src/lib.rs` (add `mod turn_cache;`)

**Interfaces:**
- Consumes: `protocol::RecentMessage`, `foreground::match_project_by_title`, `tokio::task::AbortHandle`.
- Produces (all on `turn_cache::TurnStore`, `Default`-constructible):
  - `record_turn(&mut self, project: &str, last_message: String, recent: Vec<RecentMessage>) -> u64`
  - `set_abort(&mut self, project: &str, turn: u64, handle: AbortHandle)`
  - `store_ai(&mut self, project: &str, turn: u64, replies: Vec<String>) -> bool`
  - `get(&self, project: &str) -> Option<&TurnEntry>` where `turn_cache::TurnEntry { pub last_message: String, pub recent_messages: Vec<RecentMessage>, pub turn: u64, pub ai_replies: Option<Vec<String>>, pub abort: Option<AbortHandle> }`
  - `resolve_project(&self, title: Option<&str>) -> Option<String>`
  - `turn_cache::MAX_PROJECTS: usize = 8`

- [ ] **Step 1: Write the failing tests** (in `turn_cache.rs`; recency is the turn counter itself — deterministic, no clocks)

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn rm(text: &str) -> Vec<protocol::RecentMessage> {
        vec![protocol::RecentMessage { role: "assistant".into(), text: text.into() }]
    }

    #[test]
    fn record_turn_bumps_and_isolates_projects() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "msg a".into(), rm("a"));
        let t2 = s.record_turn("B", "msg b".into(), rm("b"));
        assert!(t2 > t1);
        assert_eq!(s.get("A").unwrap().last_message, "msg a");
        assert_eq!(s.get("B").unwrap().last_message, "msg b");
    }

    #[test]
    fn store_ai_rejects_stale_turns_and_new_turn_clears_replies() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        assert!(s.store_ai("A", t1, vec!["r1".into()]));
        assert_eq!(s.get("A").unwrap().ai_replies.as_deref(), Some(&["r1".to_string()][..]));

        let t2 = s.record_turn("A", "two".into(), rm("2"));
        assert!(s.get("A").unwrap().ai_replies.is_none()); // cleared by the new turn
        assert!(!s.store_ai("A", t1, vec!["stale".into()])); // old turn rejected
        assert!(s.get("A").unwrap().ai_replies.is_none());
        assert!(s.store_ai("A", t2, vec!["fresh".into()]));
        assert!(!s.store_ai("unknown", t2, vec!["x".into()]));
    }

    #[test]
    fn evicts_oldest_project_beyond_capacity() {
        let mut s = TurnStore::default();
        for i in 0..(MAX_PROJECTS + 1) {
            s.record_turn(&format!("p{i}"), "m".into(), rm("m"));
        }
        assert!(s.get("p0").is_none()); // oldest evicted
        assert!(s.get(&format!("p{MAX_PROJECTS}")).is_some());
    }

    #[test]
    fn resolve_project_prefers_unique_title_match_else_most_recent() {
        let mut s = TurnStore::default();
        s.record_turn("alpha", "m".into(), rm("m"));
        s.record_turn("beta", "m".into(), rm("m"));
        assert_eq!(s.resolve_project(Some("src/x.rs - alpha - Visual Studio Code")), Some("alpha".into()));
        // No/ambiguous title -> most recently updated (beta).
        assert_eq!(s.resolve_project(Some("unrelated")), Some("beta".into()));
        assert_eq!(s.resolve_project(None), Some("beta".into()));
        // A fresh turn on alpha makes IT most recent.
        s.record_turn("alpha", "m2".into(), rm("m2"));
        assert_eq!(s.resolve_project(None), Some("alpha".into()));
        assert_eq!(TurnStore::default().resolve_project(None), None);
    }

    #[tokio::test]
    async fn record_turn_aborts_the_superseded_generation() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        let task = tokio::spawn(async { tokio::time::sleep(std::time::Duration::from_secs(60)).await; });
        s.set_abort("A", t1, task.abort_handle());
        s.record_turn("A", "two".into(), rm("2")); // supersedes -> aborts
        assert!(task.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn set_abort_ignores_stale_turns() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        let t2 = s.record_turn("A", "two".into(), rm("2"));
        assert!(t2 > t1);
        let task = tokio::spawn(async {});
        s.set_abort("A", t1, task.abort_handle()); // stale -> dropped
        assert!(s.get("A").unwrap().abort.is_none());
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p app`
Expected: compile FAIL — module exists but types don't (after adding `mod turn_cache;` to `app/src-tauri/src/lib.rs`).

- [ ] **Step 3: Implement `app/src-tauri/src/turn_cache.rs`**

```rust
//! Per-project cache of the latest turn: last message (rule matching), recent exchanges
//! (AI context), the generated suggestions, and the in-flight generation's abort handle.
//! Replaces the old daemon-wide `last_message` cache (the multi-session quick-reply bug).
//! Recency = the global turn counter, so behavior is deterministic (no clocks).

use std::collections::HashMap;
use tokio::task::AbortHandle;

pub const MAX_PROJECTS: usize = 8;

pub struct TurnEntry {
    pub last_message: String,
    pub recent_messages: Vec<protocol::RecentMessage>,
    /// The turn id this entry was written at; store_ai/set_abort with any other id are stale.
    pub turn: u64,
    /// None = not generated (yet / failed / disabled). Some = ready to show.
    pub ai_replies: Option<Vec<String>>,
    /// In-flight generation for this turn, aborted when a new turn supersedes it.
    pub abort: Option<AbortHandle>,
}

#[derive(Default)]
pub struct TurnStore {
    entries: HashMap<String, TurnEntry>,
    next_turn: u64,
}

impl TurnStore {
    /// A new Stop arrived for `project`: bump the counter, clear stale AI replies, abort any
    /// in-flight generation, and evict the least-recent project beyond capacity.
    pub fn record_turn(&mut self, project: &str, last_message: String, recent: Vec<protocol::RecentMessage>) -> u64 {
        self.next_turn += 1;
        let turn = self.next_turn;
        if let Some(e) = self.entries.get_mut(project) {
            if let Some(h) = e.abort.take() { h.abort(); }
            e.last_message = last_message;
            e.recent_messages = recent;
            e.turn = turn;
            e.ai_replies = None;
        } else {
            self.entries.insert(project.to_string(), TurnEntry {
                last_message, recent_messages: recent, turn, ai_replies: None, abort: None,
            });
            if self.entries.len() > MAX_PROJECTS {
                if let Some(oldest) = self.entries.iter().min_by_key(|(_, e)| e.turn).map(|(k, _)| k.clone()) {
                    if let Some(mut e) = self.entries.remove(&oldest) {
                        if let Some(h) = e.abort.take() { h.abort(); }
                    }
                }
            }
        }
        turn
    }

    /// Attach the spawned generation's abort handle — only if `turn` is still current.
    pub fn set_abort(&mut self, project: &str, turn: u64, handle: AbortHandle) {
        if let Some(e) = self.entries.get_mut(project) {
            if e.turn == turn { e.abort = Some(handle); }
        }
    }

    /// Store generation output; false (dropped) if the turn was superseded meanwhile.
    pub fn store_ai(&mut self, project: &str, turn: u64, replies: Vec<String>) -> bool {
        match self.entries.get_mut(project) {
            Some(e) if e.turn == turn => { e.ai_replies = Some(replies); e.abort = None; true }
            _ => false,
        }
    }

    pub fn get(&self, project: &str) -> Option<&TurnEntry> {
        self.entries.get(project)
    }

    /// Which project's cache should the palette serve? Unique window-title match wins;
    /// otherwise the most recently updated project (exactly the old daemon-wide behavior).
    pub fn resolve_project(&self, title: Option<&str>) -> Option<String> {
        if let Some(t) = title {
            let names: Vec<String> = self.entries.keys().cloned().collect();
            if let Some(p) = foreground::match_project_by_title(t, &names) {
                return Some(p);
            }
        }
        self.entries.iter().max_by_key(|(_, e)| e.turn).map(|(k, _)| k.clone())
    }
}
```

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p app`
Expected: PASS (turn_cache tests; rest of app still compiles — nothing consumes the module yet).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/turn_cache.rs app/src-tauri/src/lib.rs
git commit -m "feat(app): per-project TurnStore with staleness + abort + eviction"
```

---

### Task 9: Daemon wiring — observe→generate, per-project palette, live pop-in (backend)

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (AppState: replace `last_message` with `turns` + add `palette_project`)
- Modify: `app/src-tauri/src/lib.rs` (AppState init; register `palette::palette_grow`)
- Modify: `app/src-tauri/src/presenter.rs` (`observe`)
- Modify: `app/src-tauri/src/palette.rs` (`request_show`, `dismiss`, new `ai_ready` + `palette_grow`)
- Modify: `app/src-tauri/Cargo.toml` (add `suggest = { path = "../../crates/suggest" }`)

**Interfaces:**
- Consumes: `turn_cache::TurnStore` (Task 8), `suggest::{Endpoint, generate}` (Task 6), `foreground::window_title` (Task 7), `classify::AiConfig` (Task 3).
- Produces:
  - `AppState.turns: Mutex<crate::turn_cache::TurnStore>` (replaces `last_message`), `AppState.palette_project: Mutex<Option<String>>`
  - `palette::ai_ready(app: &AppHandle, project: &str, turn: u64, replies: Vec<String>)`
  - Tauri command `palette::palette_grow(app, width: f64, height: f64)` (resize keeping the bottom edge anchored)
  - Palette payload gains `"ai": Vec<String>`; new window event `ma://palette-ai` with `{ "replies": [...] }`.

This task is glue (Win32/window/event paths the repo verifies by running); the logic it composes was unit-tested in Tasks 3–8. TDD here = keep `cargo test` green at every step and verify behavior manually in Task 15.

- [ ] **Step 1: AppState + init**

In `settings_window.rs`, replace the `last_message` field with:

```rust
    /// Per-project cache of the latest turn (last message, context, AI suggestions).
    /// Replaces the old daemon-wide last_message (the multi-session quick-reply bug).
    pub turns: Mutex<crate::turn_cache::TurnStore>,
    /// Which project's replies the currently-visible palette is showing (None = no palette).
    /// Gates the live `ma://palette-ai` push so a late generation for project A can never
    /// pop into a palette showing project B.
    pub palette_project: Mutex<Option<String>>,
```

In `lib.rs` AppState init, replace `last_message: std::sync::Mutex::new(String::new()),` with:

```rust
                turns: std::sync::Mutex::new(turn_cache::TurnStore::default()),
                palette_project: std::sync::Mutex::new(None),
```

Add `suggest = { path = "../../crates/suggest" }` to `app/src-tauri/Cargo.toml` `[dependencies]`.

- [ ] **Step 2: `presenter.rs` — observe records the turn and spawns generation**

Replace the existing `observe` impl:

```rust
    fn observe(&self, req: &Request) {
        // Only Stop notifications carry conversation context.
        if req.last_message.is_empty() && req.recent_messages.is_empty() {
            return;
        }
        let st = self.app.state::<crate::settings_window::AppState>();
        let (ai_cfg, game_mode, rule_replies) = {
            let cfg = st.config.lock().unwrap();
            (
                cfg.quick_reply.ai.clone(),
                cfg.game_mode,
                classify::resolve_quick_replies(&req.last_message, &cfg.quick_reply),
            )
        };
        let turn = st.turns.lock().unwrap().record_turn(
            &req.project, req.last_message.clone(), req.recent_messages.clone());

        // Spawn background suggestion generation — never on the alert path's critical line.
        // Skipped when disabled, in game mode (GPU belongs to the game), or without context.
        if !ai_cfg.enabled || game_mode || req.recent_messages.is_empty() {
            return;
        }
        let ep = suggest::Endpoint {
            base_url: ai_cfg.base_url, model: ai_cfg.model, api_key: ai_cfg.api_key,
        };
        let project = req.project.clone();
        let exchanges = req.recent_messages.clone();
        let app = self.app.clone();
        // observe() runs inside the pipe server's tokio context, so tokio::spawn is safe and
        // gives us an AbortHandle (tauri's spawn wrapper does not expose one).
        let task = tokio::spawn(async move {
            match suggest::generate(&ep, &exchanges, &rule_replies).await {
                Ok(replies) => crate::palette::ai_ready(&app, &project, turn, replies),
                Err(e) => eprintln!("mouse-alerts: AI suggestions failed: {e}"),
            }
        });
        st.turns.lock().unwrap().set_abort(&req.project, turn, task.abort_handle());
    }
```

- [ ] **Step 3: `palette.rs` — per-project resolve, ai payload, live push, grow**

Replace the resolve block in `request_show` (the `let (responses, theme, text_scale) = { ... }` block) with:

```rust
    let (responses, ai, theme, text_scale, project) = {
        let st = app.state::<AppState>();
        let title = foreground::window_title(hwnd);
        let turns = st.turns.lock().unwrap();
        let project = turns.resolve_project(title.as_deref());
        let (last, ai) = project.as_deref().and_then(|p| turns.get(p))
            .map(|e| (e.last_message.clone(), e.ai_replies.clone().unwrap_or_default()))
            .unwrap_or_default();
        let cfg = st.config.lock().unwrap();
        (
            classify::resolve_quick_replies(&last, &cfg.quick_reply),
            ai,
            cfg.theme.clone(),
            cfg.text_scale,
            project,
        )
    };
    if responses.is_empty() && ai.is_empty() {
        return;
    }
    *app.state::<AppState>().palette_project.lock().unwrap() = project;
```

Extend the payload: `json!({ "responses": responses, "ai": ai, "theme": theme, "textScale": text_scale })`.

In `dismiss`, alongside clearing `reply_hwnd`, add:

```rust
    *app.state::<AppState>().palette_project.lock().unwrap() = None;
```

Add the two new functions:

```rust
/// A background generation finished. Store it (dropped if the turn was superseded); if the
/// palette is up and showing this project, push the AI section live.
pub fn ai_ready(app: &AppHandle, project: &str, turn: u64, replies: Vec<String>) {
    let st = app.state::<AppState>();
    if !st.turns.lock().unwrap().store_ai(project, turn, replies.clone()) {
        return; // stale — a newer turn owns this project now
    }
    if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
        return;
    }
    if st.palette_project.lock().unwrap().as_deref() != Some(project) {
        return;
    }
    let payload = json!({ "replies": replies });
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("palette") {
            let _ = win.emit("ma://palette-ai", payload);
        }
    });
}

/// Frontend re-measured after the AI section popped in: resize KEEPING THE BOTTOM EDGE anchored
/// (the palette grows up from the cursor; palette_ready would re-anchor at the CURRENT cursor
/// position, teleporting a palette the user is about to click).
#[tauri::command]
pub fn palette_grow(app: AppHandle, width: f64, height: f64) {
    if !PALETTE_VISIBLE.load(Ordering::Relaxed) {
        return;
    }
    if let Some(win) = app.get_webview_window("palette") {
        if let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) {
            let scale = win.scale_factor().unwrap_or(1.0);
            let new_w = ((width.max(80.0)) * scale).ceil() as u32;
            let new_h = ((height.max(40.0)) * scale).ceil() as u32;
            let bottom = pos.y + size.height as i32;
            let _ = win.set_size(tauri::PhysicalSize::new(new_w, new_h));
            let _ = win.set_position(tauri::PhysicalPosition::new(pos.x, bottom - new_h as i32));
        }
    }
}
```

Register `palette::palette_grow` in the `invoke_handler` list in `lib.rs`.

- [ ] **Step 4: Verify everything still compiles and tests pass**

Run: `cargo test`
Expected: PASS — grep for remaining `last_message.lock()` references (`app/src-tauri`): there must be none.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri crates
git commit -m "feat(app): per-project palette + background AI generation + live pop-in (backend)"
```

---

### Task 10: Palette frontend — AI section + live pop-in

**Files:**
- Modify: `app/src/palette-ui.ts`, `app/src/palette.ts`, `app/src/palette.css`
- Test: `app/src/palette-ui.test.ts` (create if absent)

**Interfaces:**
- Consumes: payload field `ai: string[]` on `ma://palette` and `{ replies: string[] }` on `ma://palette-ai`; Tauri command `palette_grow` (Task 9).
- Produces: `buildPalette(responses: string[], ai?: string[]): HTMLElement` — AI items are `.qr-item.qr-ai` under a `.qr-ai-head` header; clicking any `.qr-item` (AI or canned) types it (existing `pick_reply` path is class-based and needs no change).

- [ ] **Step 1: Write the failing tests** (`app/src/palette-ui.test.ts`)

```ts
import { describe, expect, it } from "vitest";
import { buildPalette } from "./palette-ui";

describe("buildPalette AI section", () => {
  it("renders canned replies only when ai is empty", () => {
    const el = buildPalette(["yes", "no"], []);
    expect(el.querySelectorAll(".qr-item").length).toBe(2);
    expect(el.querySelector(".qr-ai-head")).toBeNull();
  });

  it("renders an AI section under the canned replies", () => {
    const el = buildPalette(["yes"], ["commit it", "run tests first"]);
    const items = [...el.querySelectorAll(".qr-item")];
    expect(items.length).toBe(3);
    expect(el.querySelector(".qr-ai-head")?.textContent).toContain("AI");
    expect(items[1].classList.contains("qr-ai")).toBe(true);
    expect(items[2].textContent).toBe("run tests first");
  });

  it("renders ai-only palettes and escapes html", () => {
    const el = buildPalette([], ["<b>bold</b>"]);
    expect(el.querySelectorAll(".qr-item.qr-ai").length).toBe(1);
    expect(el.querySelector(".qr-item")!.innerHTML).toContain("&lt;b&gt;");
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `cd app && npx vitest run`
Expected: FAIL — `buildPalette` doesn't accept/render `ai`.

- [ ] **Step 3: Implement**

`app/src/palette-ui.ts`:

```ts
// Pure builder for the quick-reply palette. Canned responses first, then an optional
// AI-suggestions section (.qr-ai-head + .qr-item.qr-ai). Text is escaped everywhere.
import { escapeHtml } from "./escape";

const item = (text: string, extra = "") =>
  `<button class="qr-item${extra}" type="button">${escapeHtml(text)}</button>`;

export function buildPalette(responses: string[], ai: string[] = []): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-palette";
  root.innerHTML =
    responses.map((r) => item(r)).join("") +
    (ai.length
      ? `<div class="qr-ai-head">AI suggestions</div>` + ai.map((r) => item(r, " qr-ai")).join("")
      : "");
  return root;
}
```

`app/src/palette.ts` — keep the shown state, render `ai`, handle the live event (replace the `listen` block; the click/Escape handlers are unchanged):

```ts
let shown: { responses: string[]; ai: string[] } | null = null;

function render(measureCmd: "palette_ready" | "palette_grow") {
  if (!shown) return;
  const palette = buildPalette(shown.responses, shown.ai);
  root.replaceChildren(palette);
  const PAD = 10;
  requestAnimationFrame(() => {
    const r = palette.getBoundingClientRect();
    invoke(measureCmd, {
      width: Math.ceil(r.width) + PAD * 2,
      height: Math.ceil(r.height) + PAD * 2,
    });
  });
}

listen<{ responses: string[]; ai?: string[]; theme?: string; textScale?: number }>("ma://palette", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  shown = { responses: e.payload.responses, ai: e.payload.ai ?? [] };
  render("palette_ready");
});

// Late generation finished while the palette is up: append the AI section and grow in place.
listen<{ replies: string[] }>("ma://palette-ai", (e) => {
  if (!shown || e.payload.replies.length === 0) return;
  shown.ai = e.payload.replies;
  render("palette_grow");
});
```

`app/src/palette.css` additions (match existing palette styling variables):

```css
.qr-ai-head {
  font-size: 0.72rem;
  opacity: 0.65;
  margin: 6px 2px 2px;
  text-transform: uppercase;
  letter-spacing: 0.06em;
}
.qr-item.qr-ai {
  border-left: 2px solid var(--accent, #d97757);
}
```

- [ ] **Step 4: Run to verify pass**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src
git commit -m "feat(palette): AI suggestions section + live pop-in rendering"
```

---

### Task 11: Settings backend — AI/judge get/set + list-models + test-connection commands

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs`
- Modify: `app/src-tauri/src/lib.rs` (register commands)

**Interfaces:**
- Consumes: `classify::{AiConfig, JudgeConfig}` (Task 3), `suggest::{Endpoint, list_models}` (Task 6).
- Produces:
  - `quick_replies_json` gains `"ai": { "enabled", "baseUrl", "model", "apiKey" }` and `"judge": { "baseUrl", "model", "apiKey" }` (camelCase out).
  - Pure `apply_ai_settings(cfg: &mut classify::Config, ai: classify::AiConfig, judge: classify::JudgeConfig)`.
  - Commands: `set_ai_settings(state, enabled, base_url, model, api_key, judge_base_url, judge_model, judge_api_key)` (snake_case args, persists); async `ai_list_models(state) -> Result<Vec<String>, String>`; async `ai_test_connection(state) -> Result<String, String>` ("connected — N models, using X").
  - `endpoint_from(ai: &classify::AiConfig) -> suggest::Endpoint` and `judge_endpoint_from(j: &classify::JudgeConfig) -> suggest::Endpoint` (pub, reused by Task 13).

- [ ] **Step 1: Write the failing tests**

```rust
    #[test]
    fn quick_replies_json_includes_ai_and_judge() {
        let cfg = classify::Config::default();
        let v = quick_replies_json(&cfg);
        assert_eq!(v["ai"]["enabled"], false);
        assert_eq!(v["ai"]["baseUrl"], "http://localhost:1234/v1");
        assert_eq!(v["ai"]["model"], "");
        assert_eq!(v["judge"]["baseUrl"], "");
    }

    #[test]
    fn apply_ai_settings_replaces_both_sections() {
        let mut cfg = classify::Config::default();
        apply_ai_settings(
            &mut cfg,
            classify::AiConfig { enabled: true, base_url: "http://x/v1".into(), model: "m".into(), api_key: "k".into() },
            classify::JudgeConfig { base_url: "http://j/v1".into(), model: "jm".into(), api_key: "jk".into() },
        );
        assert!(cfg.quick_reply.ai.enabled);
        assert_eq!(cfg.quick_reply.ai.model, "m");
        assert_eq!(cfg.quick_reply.judge.base_url, "http://j/v1");
    }

    #[test]
    fn test_connection_label_formats() {
        assert_eq!(
            connection_label(&["a".into(), "b".into()], ""),
            "connected \u{2014} 2 models, using a"
        );
        assert_eq!(
            connection_label(&["a".into()], "pinned"),
            "connected \u{2014} 1 models, using pinned"
        );
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p app`
Expected: compile FAIL.

- [ ] **Step 3: Implement** (in `settings_window.rs`)

Extend `quick_replies_json`'s `json!` with:

```rust
        "ai": {
            "enabled": qr.ai.enabled,
            "baseUrl": qr.ai.base_url,
            "model": qr.ai.model,
            "apiKey": qr.ai.api_key,
        },
        "judge": {
            "baseUrl": qr.judge.base_url,
            "model": qr.judge.model,
            "apiKey": qr.judge.api_key,
        },
```

Add:

```rust
/// Pure core of set_ai_settings (unit-tested without a State).
pub fn apply_ai_settings(cfg: &mut classify::Config, ai: classify::AiConfig, judge: classify::JudgeConfig) {
    cfg.quick_reply.ai = ai;
    cfg.quick_reply.judge = judge;
}

pub fn endpoint_from(ai: &classify::AiConfig) -> suggest::Endpoint {
    suggest::Endpoint { base_url: ai.base_url.clone(), model: ai.model.clone(), api_key: ai.api_key.clone() }
}

pub fn judge_endpoint_from(j: &classify::JudgeConfig) -> suggest::Endpoint {
    suggest::Endpoint { base_url: j.base_url.clone(), model: j.model.clone(), api_key: j.api_key.clone() }
}

/// "connected — N models, using X" (X = the pinned model, else the first listed).
fn connection_label(models: &[String], pinned: &str) -> String {
    let using = if pinned.is_empty() { models.first().map(String::as_str).unwrap_or("?") } else { pinned };
    format!("connected \u{2014} {} models, using {using}", models.len())
}

#[tauri::command]
pub fn set_ai_settings(
    state: tauri::State<AppState>,
    enabled: bool, base_url: String, model: String, api_key: String,
    judge_base_url: String, judge_model: String, judge_api_key: String,
) {
    let mut cfg = state.config.lock().unwrap();
    apply_ai_settings(
        &mut cfg,
        classify::AiConfig { enabled, base_url, model, api_key },
        classify::JudgeConfig { base_url: judge_base_url, model: judge_model, api_key: judge_api_key },
    );
    persist(&cfg);
}

#[tauri::command]
pub async fn ai_list_models(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let ep = endpoint_from(&state.config.lock().unwrap().quick_reply.ai);
    suggest::list_models(&ep).await
}

#[tauri::command]
pub async fn ai_test_connection(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let (ep, pinned) = {
        let cfg = state.config.lock().unwrap();
        (endpoint_from(&cfg.quick_reply.ai), cfg.quick_reply.ai.model.clone())
    };
    if suggest::list_models(&ep).await?.is_empty() {
        return Err("connected, but the server lists no models".into());
    }
    let models = suggest::list_models(&ep).await?;
    Ok(connection_label(&models, &pinned))
}
```

(Note: fetch the model list once — assign to a variable before the empty check; the snippet above shows the pieces, combine as one call.) Final `ai_test_connection` body:

```rust
    let models = suggest::list_models(&ep).await?;
    if models.is_empty() {
        return Err("connected, but the server lists no models".into());
    }
    Ok(connection_label(&models, &pinned))
```

Register `settings_window::set_ai_settings`, `settings_window::ai_list_models`, `settings_window::ai_test_connection` in `lib.rs`'s `invoke_handler`.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p app`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri
git commit -m "feat(settings): AI/judge config commands + list-models + test-connection"
```

---

### Task 12: Settings frontend — AI suggestions card

**Files:**
- Create: `app/src/ai-settings.ts`, `app/src/ai-settings.test.ts`
- Modify: `app/src/settings-ui.ts` (add `<div data-ai-mount></div>` + a tip line to the Quick Replies drawer body), `app/src/settings.ts` (wire load/save/test), `app/src/settings.css` (reuse `.qr-card` styles; add `.ai-status` + `.ai-status[data-err]`)

**Interfaces:**
- Consumes: commands `get_quick_replies` (now returns `ai`/`judge`), `set_ai_settings`, `ai_list_models`, `ai_test_connection`.
- Produces:
  - `type AiData = { enabled: boolean; baseUrl: string; model: string; apiKey: string; judgeBaseUrl: string; judgeModel: string; judgeApiKey: string }`
  - `buildAiCard(data: AiData, models: string[]): HTMLElement` — enable toggle (`.ai-enabled` checkbox), base URL (`.ai-base-url`), model `<select class="ai-model">` (first option `value=""` labeled "(auto — first available)", plus one option per model; when `data.model` isn't in `models` it is appended as a selected option so manual/Gemini values survive), an "edit manually" toggle revealing a text input (`.ai-model-manual`), API key (`.ai-api-key`, `type="password"`), Test connection button (`.ai-test`) + status span (`.ai-status`), collapsed judge sub-row with `.ai-judge-base-url` / `.ai-judge-model` / `.ai-judge-api-key`. Fields get `disabled` when `!data.enabled` (except the enable toggle).
  - `readAiCard(root: HTMLElement): AiData`

- [ ] **Step 1: Write the failing tests** (`app/src/ai-settings.test.ts`)

```ts
import { describe, expect, it } from "vitest";
import { buildAiCard, readAiCard } from "./ai-settings";

const data = {
  enabled: true, baseUrl: "http://localhost:1234/v1", model: "", apiKey: "",
  judgeBaseUrl: "", judgeModel: "", judgeApiKey: "",
};

describe("AI settings card", () => {
  it("round-trips values through build + read", () => {
    const d = { ...data, model: "qwen3-8b", apiKey: "k", judgeBaseUrl: "http://j/v1" };
    const el = buildAiCard(d, ["qwen3-8b", "llama3.1"]);
    expect(readAiCard(el)).toEqual(d);
  });

  it("model dropdown has auto first and keeps unknown pinned models", () => {
    const el = buildAiCard({ ...data, model: "gemini-2.5-flash" }, ["local-a"]);
    const opts = [...el.querySelectorAll<HTMLOptionElement>(".ai-model option")];
    expect(opts[0].value).toBe("");
    expect(opts[0].textContent).toContain("auto");
    expect(opts.some((o) => o.value === "gemini-2.5-flash" && o.selected)).toBe(true);
  });

  it("greys fields out when disabled", () => {
    const el = buildAiCard({ ...data, enabled: false }, []);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(true);
    expect(el.querySelector<HTMLInputElement>(".ai-enabled")!.disabled).toBe(false);
    expect(readAiCard(el).enabled).toBe(false);
  });

  it("api key is a password field", () => {
    const el = buildAiCard(data, []);
    expect(el.querySelector<HTMLInputElement>(".ai-api-key")!.type).toBe("password");
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `cd app && npx vitest run`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement `app/src/ai-settings.ts`**

```ts
// Pure builder/reader for the AI-suggestions card (Quick Replies drawer). settings.ts wires
// events (save on change, test button, dropdown refresh) — no invoke() calls here.
export type AiData = {
  enabled: boolean;
  baseUrl: string;
  model: string;
  apiKey: string;
  judgeBaseUrl: string;
  judgeModel: string;
  judgeApiKey: string;
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

export function buildAiCard(data: AiData, models: string[]): HTMLElement {
  const dis = data.enabled ? "" : " disabled";
  const all = models.includes(data.model) || data.model === "" ? models : [...models, data.model];
  const options =
    `<option value="">(auto — first available)</option>` +
    all.map((m) => `<option value="${esc(m)}"${m === data.model ? " selected" : ""}>${esc(m)}</option>`).join("");
  const root = document.createElement("div");
  root.className = "qr-card ai-card";
  root.innerHTML =
    `<div class="qr-card-head"><label><input class="ai-enabled" type="checkbox"${data.enabled ? " checked" : ""}/> AI suggestions</label></div>` +
    `<label class="ai-row">endpoint <input class="ai-base-url" type="text" value="${esc(data.baseUrl)}"${dis}/></label>` +
    `<label class="ai-row">model <select class="ai-model"${dis}>${options}</select>` +
    `<button class="ai-refresh" type="button" title="Refresh model list"${dis}>↻</button></label>` +
    `<label class="ai-row">API key <input class="ai-api-key" type="password" value="${esc(data.apiKey)}"${dis}/></label>` +
    `<div class="ai-row"><button class="ai-test" type="button"${dis}>Test connection</button><span class="ai-status"></span></div>` +
    `<details class="ai-judge"><summary>Judging (benchmark only)</summary>` +
    `<label class="ai-row">judge endpoint <input class="ai-judge-base-url" type="text" value="${esc(data.judgeBaseUrl)}"${dis}/></label>` +
    `<label class="ai-row">judge model <input class="ai-judge-model" type="text" value="${esc(data.judgeModel)}"${dis}/></label>` +
    `<label class="ai-row">judge API key <input class="ai-judge-api-key" type="password" value="${esc(data.judgeApiKey)}"${dis}/></label>` +
    `</details>` +
    `<div data-bench-mount></div>`;
  return root;
}

export function readAiCard(root: HTMLElement): AiData {
  const val = (sel: string) => root.querySelector<HTMLInputElement>(sel)!.value;
  return {
    enabled: root.querySelector<HTMLInputElement>(".ai-enabled")!.checked,
    baseUrl: val(".ai-base-url"),
    model: root.querySelector<HTMLSelectElement>(".ai-model")!.value,
    apiKey: val(".ai-api-key"),
    judgeBaseUrl: val(".ai-judge-base-url"),
    judgeModel: val(".ai-judge-model"),
    judgeApiKey: val(".ai-judge-api-key"),
  };
}
```

(The "edit manually" affordance is the dropdown keeping unknown values as options — typed entry happens via the judge-style text input pattern only for judge fields; for the generator model, editing `config.toml` or picking from the list covers the Gemini case since the card also keeps any already-configured value selectable. This matches the spec's "edit manually affordance" with minimal surface.)

Wire-up in `app/src/settings.ts` (inside the existing settings init, after the quick-reply editor mount):

```ts
import { buildAiCard, readAiCard, type AiData } from "./ai-settings";

async function mountAiCard() {
  const mount = document.querySelector<HTMLElement>("[data-ai-mount]");
  if (!mount) return;
  const qr = await invoke<any>("get_quick_replies");
  const data: AiData = {
    enabled: qr.ai.enabled, baseUrl: qr.ai.baseUrl, model: qr.ai.model, apiKey: qr.ai.apiKey,
    judgeBaseUrl: qr.judge.baseUrl, judgeModel: qr.judge.model, judgeApiKey: qr.judge.apiKey,
  };
  let models: string[] = [];
  try { models = await invoke<string[]>("ai_list_models"); } catch { /* server down: empty list */ }
  const card = buildAiCard(data, models);
  mount.replaceChildren(card);

  const save = () => {
    const d = readAiCard(card);
    invoke("set_ai_settings", {
      enabled: d.enabled, baseUrl: d.baseUrl, model: d.model, apiKey: d.apiKey,
      judgeBaseUrl: d.judgeBaseUrl, judgeModel: d.judgeModel, judgeApiKey: d.judgeApiKey,
    });
  };
  card.addEventListener("change", () => { save(); mountAiCard(); }); // re-render applies greying
  card.querySelector(".ai-refresh")?.addEventListener("click", () => mountAiCard());
  card.querySelector(".ai-test")?.addEventListener("click", async () => {
    const status = card.querySelector<HTMLElement>(".ai-status")!;
    status.removeAttribute("data-err");
    status.textContent = "testing…";
    try {
      status.textContent = "✓ " + (await invoke<string>("ai_test_connection"));
    } catch (e) {
      status.dataset.err = "1";
      status.textContent = String(e);
    }
  });
}
mountAiCard();
```

Note on Tauri arg casing: `invoke` args are camelCase and Tauri maps them to the command's snake_case parameters automatically (existing commands in this repo already rely on this).

In `app/src/settings-ui.ts`, inside the Quick Replies drawer body (after `<div data-qr-mount></div>`), add:

```ts
      `<div data-ai-mount></div>`,
```

`app/src/settings.css` additions:

```css
.ai-row { display: flex; align-items: center; gap: 6px; margin: 4px 0; }
.ai-row input[type="text"], .ai-row input[type="password"] { flex: 1; min-width: 0; }
.ai-status { font-size: 0.8rem; opacity: 0.8; }
.ai-status[data-err] { color: #e05d44; opacity: 1; }
```

- [ ] **Step 4: Run to verify pass**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src
git commit -m "feat(settings-ui): AI suggestions card (endpoint, model picker, test connection)"
```

---

### Task 13: Benchmark backend — sequential runner + progress events

**Files:**
- Create: `app/src-tauri/src/benchmark.rs`
- Modify: `app/src-tauri/src/lib.rs` (`mod benchmark;` + register `benchmark::run_benchmark`)

**Interfaces:**
- Consumes: `suggest::{benchmark_scenarios, chat, judge, Endpoint, SYSTEM_PROMPT, build_user_prompt, parse_suggestions}`, `settings_window::{endpoint_from, judge_endpoint_from}`, `AppState.turns` (latest real exchange).
- Produces:
  - Tauri command `run_benchmark(app, models: Vec<String>, use_judge: bool)` (async; emits to the settings window).
  - Window event `ma://benchmark`, payloads built by pure `benchmark_payload`:
    - running: `{ "model": m, "status": "running" }`
    - done: `{ "model": m, "status": "done", "coldMs": u128, "warmMs": u128, "score": f64|null, "verdict": String|null, "suggestions": [{ "scenario": name, "replies": [...] }] }`
    - error: `{ "model": m, "status": "error", "error": String }`

- [ ] **Step 1: Write the failing tests** (in `benchmark.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_payload_shape() {
        let v = benchmark_payload_done(
            "m1", 9000, vec![1500, 2100],
            &[("s1".into(), vec!["a".into()])],
            Some(suggest::JudgeVerdict { avg: 7.5, verdict: "fine".into() }),
        );
        assert_eq!(v["model"], "m1");
        assert_eq!(v["status"], "done");
        assert_eq!(v["coldMs"], 9000);
        assert_eq!(v["warmMs"], 1800); // average of warm runs
        assert_eq!(v["score"], 7.5);
        assert_eq!(v["verdict"], "fine");
        assert_eq!(v["suggestions"][0]["scenario"], "s1");
        assert_eq!(v["suggestions"][0]["replies"][0], "a");
    }

    #[test]
    fn done_payload_without_judge_has_null_score() {
        let v = benchmark_payload_done("m", 1, vec![2], &[], None);
        assert!(v["score"].is_null());
        assert!(v["verdict"].is_null());
    }

    #[test]
    fn warm_average_of_empty_is_zero() {
        let v = benchmark_payload_done("m", 1, vec![], &[], None);
        assert_eq!(v["warmMs"], 0);
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p app`
Expected: compile FAIL.

- [ ] **Step 3: Implement `app/src-tauri/src/benchmark.rs`**

```rust
//! Sequential model benchmark for the settings drawer: run the REAL suggestion pipeline over
//! the compiled-in scenarios (+ the latest real exchange when cached), time cold vs warm,
//! optionally score with the judge endpoint, and stream one `ma://benchmark` event per model.
//! Errors ARE surfaced here (the benchmark is one of the two designated visible-error places).

use crate::settings_window::{endpoint_from, judge_endpoint_from, AppState};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

/// Pure payload builder for a finished model (unit-tested).
fn benchmark_payload_done(
    model: &str,
    cold_ms: u128,
    warm_ms_runs: Vec<u128>,
    suggestions: &[(String, Vec<String>)],
    verdict: Option<suggest::JudgeVerdict>,
) -> Value {
    let warm_avg = if warm_ms_runs.is_empty() { 0 } else {
        warm_ms_runs.iter().sum::<u128>() / warm_ms_runs.len() as u128
    };
    json!({
        "model": model,
        "status": "done",
        "coldMs": cold_ms,
        "warmMs": warm_avg,
        "score": verdict.as_ref().map(|v| v.avg),
        "verdict": verdict.as_ref().map(|v| v.verdict.clone()),
        "suggestions": suggestions.iter().map(|(s, r)| json!({ "scenario": s, "replies": r })).collect::<Vec<_>>(),
    })
}

fn emit(app: &AppHandle, payload: Value) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.emit("ma://benchmark", payload);
    }
}

/// One timed suggestion run. Returns (elapsed ms, parsed replies) or the error string.
async fn timed_run(
    ep: &suggest::Endpoint,
    model: &str,
    msgs: &[protocol::RecentMessage],
) -> Result<(u128, Vec<String>), String> {
    let started = std::time::Instant::now();
    let raw = suggest::chat(ep, model, suggest::SYSTEM_PROMPT, &suggest::build_user_prompt(msgs, &[])).await?;
    Ok((started.elapsed().as_millis(), suggest::parse_suggestions(&raw)))
}

#[tauri::command]
pub async fn run_benchmark(app: AppHandle, models: Vec<String>, use_judge: bool) {
    // Snapshot config + the latest real exchange up front (locks dropped before any await).
    let (ep, judge_ep, real_exchange) = {
        let st = app.state::<AppState>();
        let cfg = st.config.lock().unwrap();
        let ep = endpoint_from(&cfg.quick_reply.ai);
        let judge_ep = judge_endpoint_from(&cfg.quick_reply.judge);
        drop(cfg);
        let turns = st.turns.lock().unwrap();
        let real = turns.resolve_project(None)
            .and_then(|p| turns.get(&p).map(|e| e.recent_messages.clone()))
            .filter(|m| !m.is_empty());
        (ep, judge_ep, real)
    };
    let judge_available = use_judge && !judge_ep.base_url.is_empty();

    let mut scenarios: Vec<(String, Vec<protocol::RecentMessage>)> = suggest::benchmark_scenarios()
        .into_iter().map(|(n, m)| (n.to_string(), m)).collect();
    if let Some(real) = real_exchange {
        scenarios.push(("your-latest-turn".to_string(), real));
    }

    for model in models {
        emit(&app, json!({ "model": model, "status": "running" }));
        // Cold run = scenario 0 (includes any JIT model load on the server side).
        let (cold_ms, first_replies) = match timed_run(&ep, &model, &scenarios[0].1).await {
            Ok(r) => r,
            Err(e) => { emit(&app, json!({ "model": model, "status": "error", "error": e })); continue; }
        };
        let mut results: Vec<(String, Vec<String>)> = vec![(scenarios[0].0.clone(), first_replies)];
        let mut warm: Vec<u128> = Vec::new();
        let mut failed: Option<String> = None;
        for (name, msgs) in &scenarios[1..] {
            match timed_run(&ep, &model, msgs).await {
                Ok((ms, replies)) => { warm.push(ms); results.push((name.clone(), replies)); }
                Err(e) => { failed = Some(e); break; }
            }
        }
        if let Some(e) = failed {
            emit(&app, json!({ "model": model, "status": "error", "error": e }));
            continue;
        }
        let verdict = if judge_available {
            suggest::judge(&judge_ep, &results).await.ok() // judge failure -> unscored card, not an error
        } else { None };
        emit(&app, benchmark_payload_done(&model, cold_ms, warm, &results, verdict));
    }
}
```

Add `mod benchmark;` and register `benchmark::run_benchmark` in `lib.rs`.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p app`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri
git commit -m "feat(benchmark): sequential model benchmark with cold/warm timing + judge events"
```

---

### Task 14: Benchmark frontend — model picks, run, result cards

**Files:**
- Create: `app/src/benchmark-ui.ts`, `app/src/benchmark-ui.test.ts`
- Modify: `app/src/settings.ts` (wire into the AI card's `[data-bench-mount]`), `app/src/settings.css`

**Interfaces:**
- Consumes: `ai_list_models`, `run_benchmark` commands; `ma://benchmark` events (Task 13); the `[data-bench-mount]` div inside `buildAiCard` (Task 12).
- Produces:
  - `type BenchResult = { model: string; status: "running" | "done" | "error"; coldMs?: number; warmMs?: number; score?: number | null; verdict?: string | null; suggestions?: { scenario: string; replies: string[] }[]; error?: string }`
  - `buildBenchPanel(models: string[]): HTMLElement` — checkbox per model (`.bench-model`), a judge checkbox (`.bench-judge`), a Run button (`.bench-run`), and a results div (`.bench-results`).
  - `buildBenchCard(r: BenchResult): HTMLElement` — result card; warm latency gets `data-speed="fast"|"ok"|"slow"` (`<2000` / `<5000` / else); includes a `use this` button (`.bench-use`, `data-model` attr) when done.
  - `latencyClass(ms: number): "fast" | "ok" | "slow"`

- [ ] **Step 1: Write the failing tests** (`app/src/benchmark-ui.test.ts`)

```ts
import { describe, expect, it } from "vitest";
import { buildBenchCard, buildBenchPanel, latencyClass } from "./benchmark-ui";

describe("benchmark UI", () => {
  it("latency bands: <2s fast, <5s ok, else slow", () => {
    expect(latencyClass(1200)).toBe("fast");
    expect(latencyClass(3500)).toBe("ok");
    expect(latencyClass(9000)).toBe("slow");
  });

  it("panel renders a checkbox per model and a run button", () => {
    const el = buildBenchPanel(["a", "b"]);
    expect(el.querySelectorAll(".bench-model").length).toBe(2);
    expect(el.querySelector(".bench-run")).not.toBeNull();
    expect(el.querySelector(".bench-judge")).not.toBeNull();
  });

  it("done card shows timings, score, suggestions and a use-this button", () => {
    const el = buildBenchCard({
      model: "m1", status: "done", coldMs: 8000, warmMs: 1500, score: 7.5, verdict: "fine",
      suggestions: [{ scenario: "s1", replies: ["commit it"] }],
    });
    expect(el.textContent).toContain("m1");
    expect(el.querySelector("[data-speed]")!.getAttribute("data-speed")).toBe("fast");
    expect(el.textContent).toContain("7.5");
    expect(el.textContent).toContain("commit it");
    expect(el.querySelector(".bench-use")!.getAttribute("data-model")).toBe("m1");
  });

  it("error card shows the error and no use-this button", () => {
    const el = buildBenchCard({ model: "m", status: "error", error: "HTTP 404" });
    expect(el.textContent).toContain("HTTP 404");
    expect(el.querySelector(".bench-use")).toBeNull();
  });

  it("escapes model-provided text", () => {
    const el = buildBenchCard({
      model: "m", status: "done", coldMs: 1, warmMs: 1, score: null, verdict: null,
      suggestions: [{ scenario: "s", replies: ["<img src=x>"] }],
    });
    expect(el.innerHTML).toContain("&lt;img");
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `cd app && npx vitest run`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement `app/src/benchmark-ui.ts`**

```ts
// Pure builders for the model benchmark (AI card footer). settings.ts wires invoke/events.
export type BenchResult = {
  model: string;
  status: "running" | "done" | "error";
  coldMs?: number;
  warmMs?: number;
  score?: number | null;
  verdict?: string | null;
  suggestions?: { scenario: string; replies: string[] }[];
  error?: string;
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

/// Warm-latency band vs. how fast a suggestion must land to beat the MB5 press.
export function latencyClass(ms: number): "fast" | "ok" | "slow" {
  return ms < 2000 ? "fast" : ms < 5000 ? "ok" : "slow";
}

export function buildBenchPanel(models: string[]): HTMLElement {
  const root = document.createElement("div");
  root.className = "bench-panel";
  root.innerHTML =
    `<div class="bench-head">Benchmark models</div>` +
    models.map((m) =>
      `<label class="bench-pick"><input class="bench-model" type="checkbox" value="${esc(m)}"/> ${esc(m)}</label>`
    ).join("") +
    `<label class="bench-pick"><input class="bench-judge" type="checkbox"/> Judge results with a frontier model</label>` +
    `<button class="bench-run" type="button"${models.length ? "" : " disabled"}>Run benchmark</button>` +
    `<div class="bench-results"></div>`;
  return root;
}

export function buildBenchCard(r: BenchResult): HTMLElement {
  const root = document.createElement("div");
  root.className = "bench-card";
  if (r.status === "running") {
    root.innerHTML = `<div class="bench-title">${esc(r.model)} — running…</div>`;
    return root;
  }
  if (r.status === "error") {
    root.innerHTML =
      `<div class="bench-title">${esc(r.model)}</div>` +
      `<div class="bench-error">${esc(r.error ?? "failed")}</div>`;
    return root;
  }
  const warm = r.warmMs ?? 0;
  const score = r.score == null ? "" : ` · score ${esc(String(r.score))}${r.verdict ? ` — ${esc(r.verdict)}` : ""}`;
  root.innerHTML =
    `<div class="bench-title">${esc(r.model)}</div>` +
    `<div class="bench-stats"><span data-speed="${latencyClass(warm)}">warm ${warm} ms</span>` +
    ` · cold ${r.coldMs ?? 0} ms${score}</div>` +
    (r.suggestions ?? []).map((s) =>
      `<div class="bench-scenario"><span class="bench-scenario-name">${esc(s.scenario)}:</span> ${s.replies.map(esc).join(" · ")}</div>`
    ).join("") +
    `<button class="bench-use" type="button" data-model="${esc(r.model)}">use this</button>`;
  return root;
}
```

Wire-up in `app/src/settings.ts` (inside `mountAiCard`, after the test-button wiring — `models` is already in scope):

```ts
  import { buildBenchPanel, buildBenchCard, type BenchResult } from "./benchmark-ui"; // top of file

  const benchMount = card.querySelector<HTMLElement>("[data-bench-mount]")!;
  const panel = buildBenchPanel(models);
  benchMount.replaceChildren(panel);
  const results = panel.querySelector<HTMLElement>(".bench-results")!;
  const cards = new Map<string, HTMLElement>();

  await listen<BenchResult>("ma://benchmark", (e) => {
    const el = buildBenchCard(e.payload);
    const prev = cards.get(e.payload.model);
    if (prev) prev.replaceWith(el); else results.appendChild(el);
    cards.set(e.payload.model, el);
  });

  panel.querySelector(".bench-run")!.addEventListener("click", () => {
    const picked = [...panel.querySelectorAll<HTMLInputElement>(".bench-model:checked")].map((i) => i.value);
    if (!picked.length) return;
    results.replaceChildren();
    cards.clear();
    invoke("run_benchmark", {
      models: picked,
      useJudge: panel.querySelector<HTMLInputElement>(".bench-judge")!.checked,
    });
  });

  results.addEventListener("click", (ev) => {
    const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>(".bench-use");
    if (!btn) return;
    card.querySelector<HTMLSelectElement>(".ai-model")!.value = btn.dataset.model ?? "";
    save();
  });
```

(`listen` is imported from `@tauri-apps/api/event`; make sure the `ma://benchmark` listener is registered once per mount — `mountAiCard` re-runs on change, so store and call the unlisten function before re-mounting, or register the listener outside `mountAiCard` at module level targeting the current `results` div. Simplest correct form: module-level `let currentResults: HTMLElement | null` + one module-level `listen` that appends into `currentResults`; `mountAiCard` sets it.)

`app/src/settings.css` additions:

```css
.bench-panel { margin-top: 8px; }
.bench-pick { display: block; font-size: 0.85rem; margin: 2px 0; }
.bench-card { border: 1px solid rgba(128,128,128,0.3); border-radius: 6px; padding: 6px 8px; margin: 6px 0; }
.bench-stats [data-speed="fast"] { color: #4caf50; }
.bench-stats [data-speed="ok"]   { color: #e0a800; }
.bench-stats [data-speed="slow"] { color: #e05d44; }
.bench-scenario { font-size: 0.78rem; opacity: 0.85; margin: 2px 0; }
.bench-error { color: #e05d44; font-size: 0.85rem; }
```

- [ ] **Step 4: Run to verify pass**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src
git commit -m "feat(benchmark-ui): model picks, run button, live result cards"
```

---

### Task 15: Test script context, docs, rebuild + manual verification

**Files:**
- Modify: `scripts/trigger-alert.ps1` (optional `-LastMessage` / `-UserMessage` params), `CLAUDE.md` (Quick Replies section: AI suggestions + per-project cache; drop the v1 single-cache limitation note)

**Interfaces:**
- Consumes: everything above.

- [ ] **Step 1: Extend `scripts/trigger-alert.ps1`**

Add parameters (keep ASCII-only):

```powershell
    [string]$LastMessage = "",
    [string]$UserMessage = ""
```

Where the request JSON object is built, add (adjust to the script's existing hashtable):

```powershell
if ($LastMessage -ne "") {
    $req.last_message = $LastMessage
    $recent = @()
    if ($UserMessage -ne "") {
        $recent += @{ role = "user"; text = $UserMessage }
    }
    $recent += @{ role = "assistant"; text = $LastMessage }
    $req.recent_messages = $recent
}
```

Verify: `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?" -UserMessage "add the search shortcut"` (with the rebuilt daemon running) primes the cache so MB5 shows AI suggestions for that exchange.

- [ ] **Step 2: Update `CLAUDE.md`**

In the Quick Replies section: replace the v1 single-cache limitation paragraph with the per-project cache behavior (title-matched project resolution, most-recent fallback, 8-project cap), and add a short **AI suggestions** paragraph: pre-generated on Stop via `[quick_reply.ai]` (OpenAI-compatible, LM Studio default, off by default), suppressed in game mode, invisible-failure on the live path, benchmark + judge in the Quick Replies drawer, `crates/suggest` owns prompts/parsing/HTTP.

- [ ] **Step 3: Full test pass + rebuild**

```powershell
cargo test
cd app; npx vitest run; npx tsc --noEmit; cd ..
cargo build --release -p hook
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle; cd ..
Start-Process "target\release\app.exe"
```

Expected: all green; daemon relaunched.

- [ ] **Step 4: Manual verification checklist** (real-world glue; requires LM Studio running with a model)

1. Tray panel → Quick Replies drawer: AI card renders; enable it; model dropdown lists LM Studio's models; **Test connection** shows "✓ connected — N models, using X". Stop LM Studio → Test connection shows the error inline.
2. `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?"` → wait ~2 s → MB5 over VS Code → palette shows canned replies + an **AI suggestions** section; clicking an AI reply types it + Enter.
3. Fire the trigger again and press MB5 **immediately** → palette opens rules-only, AI section pops in live and the palette grows upward without moving off the cursor.
4. Two projects: fire trigger-alert with different `last_message` from two different project dirs (run the script from each), focus each project's VS Code window → MB5 shows that project's replies (title match), not the other's.
5. Benchmark: tick 2+ installed models → Run → cards stream in with warm/cold timings and suggestions; with judge endpoint configured (Gemini key) + checkbox → scores + verdicts appear. Wrong port in endpoint → per-model error cards.
6. Game mode ON → fire trigger → no generation (check daemon stderr has no AI lines); palette still shows canned replies. LM Studio closed + AI enabled → same invisible fallback.
7. Real end-to-end: finish a real Claude Code turn in this repo, MB5 → suggestions reflect the actual conversation.

- [ ] **Step 5: Commit**

```bash
git add scripts/trigger-alert.ps1 CLAUDE.md
git commit -m "docs+scripts: AI quick replies context injection, per-project cache docs"
```

---

## Task order & dependencies

1 → 2 (protocol before hook) · 3, 4, 5, 7 independent after 1 · 6 needs 4+5 · 8 needs 1+7 · 9 needs 3+6+8 · 10 needs 9 · 11 needs 3+6 · 12 needs 11 · 13 needs 6+8+11 · 14 needs 12+13 · 15 last.

## Self-review notes (already applied)

- Spec coverage: protocol/hook context (T1–2), config (T3), suggest crate parser/prompt/client (T4–6), title matching (T7), per-project cache incl. multi-session fix (T8–9), live pop-in + palette (T9–10), settings card/test connection (T11–12), benchmark + judge (T13–14), script/docs/manual verification (T15). Game-mode suppression: T9 observe. Invisible failure: T9 (eprintln only). Key-never-logged: errors carry status/URL only (T6).
- Type consistency: `Endpoint`/`generate`/`chat`/`judge` signatures match between T6 producers and T9/T13 consumers; `TurnStore` API matches T8↔T9; `AiData`/card classes match T12↔T14; payload keys camelCase on events (`coldMs`/`warmMs`), snake_case in TOML.
- The one deliberate simplification vs. the spec: the generator model's "edit manually" affordance is covered by the dropdown preserving unknown/pinned values (typed entry stays possible for judge fields; a pinned Gemini generator model survives round-trips). If a raw text input for the generator model turns out to be wanted, it's a 5-line addition to `buildAiCard`.
