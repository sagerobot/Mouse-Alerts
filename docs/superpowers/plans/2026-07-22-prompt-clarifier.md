# Prompt Clarifier Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** MB5 palette row that captures the Claude Code terminal draft, asks the local LLM for vague points, walks the user through option-card Q&A at the cursor, and appends the answers as a `Clarifications:` block (with exact-backspace undo).

**Architecture:** Capture = `Esc Esc` (Claude Code saves the draft to `~/.claude/history.jsonl`) + `Up` (restores it) sent via `SendInput`; the daemon tails the jsonl for the new entry. Analysis = one `suggest` crate chat call returning strict JSON vague points. Merge = append-only typing via the existing `type_text` machinery (`\` + Enter for newlines); undo = replaying the exact backspace count. New focusable Tauri window (`enhance`) shows the Q&A cards.

**Tech Stack:** Rust (Tauri v2, windows crate, reqwest via `crates/suggest`), vanilla TS + Vitest frontend. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-07-22-prompt-clarifier-design.md` (phase-0 empirically validated).

## Global Constraints

- Windows-only Win32/WinRT glue goes under `#[cfg(windows)]`; pure predicates always compile and are unit-tested (repo convention, see `crates/foreground`).
- Config keys: snake_case in `config.toml` / `set_setting`; camelCase in `get_settings`/`get_quick_replies` JSON.
- Rebuild the daemon ONLY with `cd app && npx tauri build --no-bundle` (never bare `cargo build` for the app); stop the running daemon first: `Get-Process app | Stop-Process -Force`.
- Live-path failures never surface errors to the user: log to stderr, degrade silently (house style).
- Tests: `cargo test` from repo root; `cd app && npx vitest run`; `cd app && npx tsc --noEmit`.
- Branch: `feat/prompt-clarifier`. Commit per task.
- The LLM only ever *proposes* candidate answers; it never authors prompt content. The user's raw draft text is never deleted or rewritten.

---

### Task 1: `EnhanceConfig` in `crates/classify`

**Files:**
- Modify: `crates/classify/src/lib.rs`

**Interfaces:**
- Produces: `classify::EnhanceConfig { enabled: bool, max_questions: usize }`, reachable as `cfg.quick_reply.enhance`, TOML table `[quick_reply.enhance]`. Defaults: `enabled = false`, `max_questions = 4`.

- [ ] **Step 1: Write the failing test** — append to the `tests` module of `crates/classify/src/lib.rs`:

```rust
    #[test]
    fn enhance_config_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.enhance.enabled, false);
        assert_eq!(c.quick_reply.enhance.max_questions, 4);
        // Absent from TOML -> defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.enhance.enabled, false);
        // Round-trip preserves values.
        let mut c2 = Config::default();
        c2.quick_reply.enhance.enabled = true;
        c2.quick_reply.enhance.max_questions = 2;
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert!(back.quick_reply.enhance.enabled);
        assert_eq!(back.quick_reply.enhance.max_questions, 2);
        // Parses from the TOML table form.
        let c3 = Config::from_toml("[quick_reply.enhance]\nenabled = true").unwrap();
        assert!(c3.quick_reply.enhance.enabled);
        assert_eq!(c3.quick_reply.enhance.max_questions, 4);
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p classify enhance_config`
Expected: FAIL — `no field 'enhance' on QuickReplyConfig`.

- [ ] **Step 3: Implement** — in `crates/classify/src/lib.rs`, next to `JudgeConfig`:

```rust
/// Prompt-clarifier ("enhance prompt") settings. (toml table `[quick_reply.enhance]`.)
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct EnhanceConfig {
    #[serde(default = "default_enhance_enabled")]
    pub enabled: bool,
    #[serde(default = "default_enhance_max_questions")]
    pub max_questions: usize,
}

fn default_enhance_enabled() -> bool { false }
fn default_enhance_max_questions() -> usize { 4 }

impl Default for EnhanceConfig {
    fn default() -> Self {
        Self { enabled: default_enhance_enabled(), max_questions: default_enhance_max_questions() }
    }
}
```

Add to `QuickReplyConfig` (after the `judge` field, and to its `Default` impl):

```rust
    /// Prompt clarifier. (toml table `[quick_reply.enhance]`.)
    #[serde(default)]
    pub enhance: EnhanceConfig,
```
```rust
            enhance: EnhanceConfig::default(),
```

Note: `QuickReplyConfig` is also constructed literally in the `qr()` test helper in this file — add `enhance: EnhanceConfig::default(),` there too.

- [ ] **Step 4: Run tests**

Run: `cargo test -p classify`
Expected: all PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(classify): [quick_reply.enhance] config table"
```

---

### Task 2: Vague-point prompt + parser in `crates/suggest`

**Files:**
- Create: `crates/suggest/src/enhance.rs`
- Modify: `crates/suggest/src/lib.rs` (add `mod enhance; pub use enhance::*;`)
- Modify: `crates/suggest/src/parse.rs` (make `strip_think`, `first_json_array`, `clean_line` `pub(crate)`)

**Interfaces:**
- Consumes: `protocol::RecentMessage { role: String, text: String }`; `parse.rs` internals `strip_think(&str) -> String`, `first_json_array(&str) -> Option<Vec<serde_json::Value>>`, `clean_line(&str, usize) -> Option<String>`.
- Produces: `suggest::VaguePoint { point: String, key: String, options: Vec<String> }` (`#[derive(Debug, Clone, PartialEq, serde::Serialize)]`), `suggest::ENHANCE_SYSTEM_PROMPT: &str`, `suggest::build_enhance_prompt(draft: &str, exchanges: &[RecentMessage]) -> String`, `suggest::parse_vague_points(raw: &str, max: usize) -> Vec<VaguePoint>`.

- [ ] **Step 1: Write the failing tests** — `crates/suggest/src/enhance.rs` skeleton with tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use protocol::RecentMessage;

    #[test]
    fn prompt_contains_draft_context_and_contract() {
        let p = build_enhance_prompt(
            "add a timer to the popup",
            &[RecentMessage { role: "assistant".into(), text: "Done with the popup.".into() }],
        );
        assert!(p.contains("add a timer to the popup"));
        assert!(p.contains("Done with the popup."));
        assert!(p.contains("JSON array"));
    }

    #[test]
    fn prompt_omits_context_section_when_no_exchanges() {
        let p = build_enhance_prompt("do the thing", &[]);
        assert!(!p.contains("Recent conversation"));
        assert!(p.contains("do the thing"));
    }

    #[test]
    fn parses_points_clamping_options_and_count() {
        let raw = r#"Sure! [
          {"point":"How long should the timer run?","key":"timer duration","options":["3 s","5 s","10 s"]},
          {"point":"Which corner?","key":"popup corner","options":["top-right","bottom-right"]},
          {"point":"Third","key":"k3","options":["a","b"]},
          {"point":"Fourth","key":"k4","options":["a","b"]},
          {"point":"Fifth","key":"k5","options":["a","b"]}
        ] done"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts.len(), 4); // capped at max
        assert_eq!(pts[0].key, "timer duration");
        assert_eq!(pts[0].options, vec!["3 s", "5 s", "10 s"]);
    }

    #[test]
    fn drops_malformed_entries_and_single_option_points() {
        let raw = r#"[
          {"point":"ok","key":"k","options":["a","b"]},
          {"point":"only one option","key":"k2","options":["a"]},
          {"point":"no options","key":"k3"},
          {"key":"no point text","options":["a","b"]},
          "not an object"
        ]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts.len(), 1);
        assert_eq!(pts[0].key, "k");
    }

    #[test]
    fn caps_option_list_at_six_and_cleans_lines() {
        let raw = r#"[{"point":"p","key":"k","options":["a","b","c","d","e","f","g","h"]}]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts[0].options.len(), 6);
        // Control chars in strings are flattened to one line.
        let raw2 = "[{\"point\":\"line\\nbreak\",\"key\":\"k\",\"options\":[\"a\",\"b\"]}]";
        assert_eq!(parse_vague_points(raw2, 4)[0].point, "line break");
    }

    #[test]
    fn garbage_and_empty_input_yield_no_points() {
        assert!(parse_vague_points("no json here", 4).is_empty());
        assert!(parse_vague_points("[]", 4).is_empty());
        assert!(parse_vague_points("", 4).is_empty());
    }

    #[test]
    fn missing_key_falls_back_to_truncated_point() {
        let raw = r#"[{"point":"Which mouse button should trigger it?","options":["MB4","MB5"]}]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts[0].key, "Which mouse button should trigger it?");
    }

    #[test]
    fn system_prompt_forbids_inventing_and_allows_empty() {
        assert!(ENHANCE_SYSTEM_PROMPT.contains("not invent"));
        assert!(ENHANCE_SYSTEM_PROMPT.contains("[]"));
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p suggest enhance`
Expected: FAIL to compile (module/functions missing).

- [ ] **Step 3: Implement** — top of `crates/suggest/src/enhance.rs`:

```rust
//! Prompt-clarifier ("enhance prompt"): find the small concrete decisions a draft prompt
//! leaves unspecified, each with candidate answers. The model only ever PROPOSES options;
//! the user decides. Parsing is strict-but-tolerant: garbage output = no points, never an error.

use crate::parse::{clean_line, first_json_array, strip_think};
use protocol::RecentMessage;

const MAX_OPTIONS: usize = 6;
const MIN_OPTIONS: usize = 2;
const MAX_POINT_CHARS: usize = 120;
const MAX_KEY_CHARS: usize = 40;
const MAX_OPTION_CHARS: usize = 60;
const MAX_CTX_CHARS: usize = 1200;

/// One underspecified decision in the draft, with candidate answers (most likely first).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct VaguePoint {
    /// One-line question to the developer.
    pub point: String,
    /// 2-4 word noun label used in the appended "Clarifications:" block.
    pub key: String,
    pub options: Vec<String>,
}

pub const ENHANCE_SYSTEM_PROMPT: &str = r#"You review a developer's DRAFT instruction to a coding agent before it is sent. List the small, concrete decisions the draft leaves unspecified that the developer would want to decide themselves - durations, sizes, key/button choices, counts, which of two named things is meant.
Rules:
- Only include a point when the draft genuinely leaves it open AND it is simple and concretely answerable. Do not invent requirements. Do not ask about code style, process, or things the agent can decide fine on its own.
- Returning an empty array [] is a GOOD answer for a complete draft. Most drafts need 0-2 points.
- Each point: "point" = one short question to the developer; "key" = a 2-4 word noun label like "timer duration"; "options" = 2 to 6 short plausible answers, most likely first.
- Answer ONLY with the JSON array. No prose.
Examples:
Draft: "add a timer that closes the popup"
Output: [{"point":"How long should the timer run before closing?","key":"timer duration","options":["3 s","5 s","10 s","30 s"]}]
Draft: "rename engage_hwnd to alert_target_hwnd everywhere and update the comments"
Output: []"#;

/// User-role prompt: optional conversation tail (newest-biased), the draft, contract restated.
pub fn build_enhance_prompt(draft: &str, exchanges: &[RecentMessage]) -> String {
    let mut p = String::new();
    if !exchanges.is_empty() {
        p.push_str("Recent conversation (context only - the draft below is what you analyze):\n\n");
        for m in exchanges {
            let role = if m.role == "user" { "USER" } else { "ASSISTANT" };
            let text: String = {
                let n = m.text.chars().count();
                if n <= MAX_CTX_CHARS { m.text.clone() } else { m.text.chars().skip(n - MAX_CTX_CHARS).collect() }
            };
            p.push_str(&format!("{role}: {text}\n\n"));
        }
    }
    p.push_str(&format!("Draft instruction:\n{draft}\n\nReply with ONLY the JSON array of points ([] if none)."));
    p
}

/// Extract up to `max` well-formed points. Any structural failure drops the entry (or
/// everything) silently - the live path shows "nothing vague found" rather than an error.
pub fn parse_vague_points(raw: &str, max: usize) -> Vec<VaguePoint> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    let mut out = Vec::new();
    for v in values {
        let Some(point) = v["point"].as_str().and_then(|s| clean_line(s.trim(), MAX_POINT_CHARS)) else { continue };
        let options: Vec<String> = v["options"].as_array().map(|a| {
            a.iter()
                .filter_map(|o| o.as_str())
                .filter_map(|o| clean_line(o.trim(), MAX_OPTION_CHARS))
                .take(MAX_OPTIONS)
                .collect()
        }).unwrap_or_default();
        if options.len() < MIN_OPTIONS { continue; }
        let key = v["key"].as_str().and_then(|s| clean_line(s.trim(), MAX_KEY_CHARS))
            .unwrap_or_else(|| point.chars().take(MAX_KEY_CHARS).collect());
        out.push(VaguePoint { point, key, options });
        if out.len() == max { break; }
    }
    out
}
```

In `crates/suggest/src/parse.rs` change the three visibilities:
`fn clean_line` → `pub(crate) fn clean_line`, `fn strip_think` → `pub(crate) fn strip_think`, `fn first_json_array` → `pub(crate) fn first_json_array`.

In `crates/suggest/src/lib.rs` add `mod enhance;` and `pub use enhance::*;`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p suggest`
Expected: all PASS (existing parse tests unaffected).

- [ ] **Step 5: Commit**

```bash
git add crates/suggest/src/enhance.rs crates/suggest/src/lib.rs crates/suggest/src/parse.rs
git commit -m "feat(suggest): vague-point prompt + strict parser for the prompt clarifier"
```

---

### Task 3: `find_vague_points` client call

**Files:**
- Modify: `crates/suggest/src/client.rs`

**Interfaces:**
- Consumes: `Endpoint`, private `resolve_model`, `chat`; Task 2's `build_enhance_prompt`, `parse_vague_points`, `ENHANCE_SYSTEM_PROMPT`, `VaguePoint`.
- Produces: `suggest::find_vague_points(ep: &Endpoint, draft: &str, exchanges: &[RecentMessage], max: usize) -> Result<Vec<VaguePoint>, String>` (async). `Ok(vec![])` is a legitimate "nothing vague" result; `Err` only for transport/model failures.

- [ ] **Step 1: Implement** (thin wrapper over already-tested parts, mirroring `generate`; no new unit test — transport is exercised manually, parsing is covered by Task 2):

```rust
/// Prompt-clarifier entry point: draft + context in, vague points out. Ok(empty) is a
/// legitimate "nothing vague found"; Err only for transport/model failures.
pub async fn find_vague_points(
    ep: &Endpoint, draft: &str, exchanges: &[RecentMessage], max: usize,
) -> Result<Vec<crate::enhance::VaguePoint>, String> {
    let model = resolve_model(ep).await?;
    let raw = chat(ep, &model, crate::enhance::ENHANCE_SYSTEM_PROMPT,
                   &crate::enhance::build_enhance_prompt(draft, exchanges)).await?;
    Ok(crate::enhance::parse_vague_points(&raw, max))
}
```

- [ ] **Step 2: Verify it compiles and nothing broke**

Run: `cargo test -p suggest`
Expected: all PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/suggest/src/client.rs
git commit -m "feat(suggest): find_vague_points client call"
```

---

### Task 4: Keystroke helpers in `crates/foreground`

**Files:**
- Modify: `crates/foreground/src/lib.rs`

**Interfaces:**
- Consumes: existing private `tap_key`, the `type_text` SendInput pattern.
- Produces:
  - `foreground::backspace_count(appended: &str) -> usize` — pure, all platforms.
  - `foreground::NEWLINE_BACKSPACES: usize` — pub const, = 1.
  - `foreground::capture_draft_keys(hwnd: isize)` — focus + `Esc`,`Esc`,`Up` with pacing (`#[cfg(windows)]`, no-op stub otherwise). BLOCKING (sleeps ~300 ms) — callers use `spawn_blocking`.
  - `foreground::type_append(hwnd: isize, text: &str)` — focus + type; `'\n'` becomes literal `'\\'` + Enter (Claude Code quick-escape newline); NEVER a trailing Enter. Blocking, `#[cfg(windows)]` + stub.
  - `foreground::send_backspaces(hwnd: isize, n: usize)` — focus + n Backspace taps. Blocking, `#[cfg(windows)]` + stub.

- [ ] **Step 1: Write the failing test** — append to `crates/foreground/src/lib.rs` tests:

```rust
    #[test]
    fn backspace_count_counts_chars_with_newline_cost() {
        assert_eq!(backspace_count(""), 0);
        assert_eq!(backspace_count("abc"), 3);
        // '\n' costs NEWLINE_BACKSPACES (the '\'+Enter quick escape leaves one newline char).
        assert_eq!(backspace_count("a\nb"), 2 + NEWLINE_BACKSPACES);
        // Chars, not bytes: multi-byte chars are one backspace each.
        assert_eq!(backspace_count("é—"), 2);
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p foreground backspace_count`
Expected: FAIL — function not found.

- [ ] **Step 3: Implement** — add near `type_text`:

```rust
/// Backspaces per typed newline. `type_append` types '\' + Enter (Claude Code's quick-escape),
/// which leaves ONE newline character in the input buffer. If manual testing shows the '\'
/// survives in the buffer too, bump this to 2 — it is the single knob the undo math turns on.
pub const NEWLINE_BACKSPACES: usize = 1;

/// How many Backspace presses erase exactly the text `type_append` typed. Pure → unit-tested.
pub fn backspace_count(appended: &str) -> usize {
    appended.chars()
        .map(|c| if c == '\n' { NEWLINE_BACKSPACES } else { 1 })
        .sum()
}

/// Capture the Claude Code draft: focus `hwnd`, then Esc Esc (Claude Code clears the input and
/// saves the draft to ~/.claude/history.jsonl) and Up (restores it, image chips included —
/// verified empirically 2026-07-22). Pacing sleeps let the TUI process each step; callers run
/// this on a blocking thread. `SetForegroundWindow` is legal here because the palette click
/// granted us the last-input privilege.
#[cfg(windows)]
pub fn capture_draft_keys(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_UP};
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        std::thread::sleep(std::time::Duration::from_millis(80));
        tap_key(VK_ESCAPE);
        std::thread::sleep(std::time::Duration::from_millis(60));
        tap_key(VK_ESCAPE);
        std::thread::sleep(std::time::Duration::from_millis(160));
        tap_key(VK_UP);
    }
}

#[cfg(not(windows))]
pub fn capture_draft_keys(_hwnd: isize) {}

/// Focus `hwnd` and type `text` WITHOUT ever submitting: '\n' is typed as a literal '\' then
/// Enter (Claude Code's works-in-all-terminals quick-escape newline; Ctrl+J is eaten by VS
/// Code's toggle-panel binding). No trailing Enter — the user reviews and submits themselves.
#[cfg(windows)]
pub fn type_append(hwnd: isize, text: &str) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        std::thread::sleep(std::time::Duration::from_millis(60));
        let send_unit = |unit: u16| {
            let inputs = [
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE, ..Default::default() } } },
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0), wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, ..Default::default() } } },
            ];
            SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
        };
        for c in text.chars() {
            if c == '\n' {
                send_unit('\\' as u16);
                std::thread::sleep(std::time::Duration::from_millis(20));
                tap_key(VK_RETURN);
                std::thread::sleep(std::time::Duration::from_millis(20));
            } else {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) { send_unit(*unit); }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn type_append(_hwnd: isize, _text: &str) {}

/// Focus `hwnd` and press Backspace `n` times — the exact inverse of a `type_append` (count
/// from `backspace_count`). Backspace on an already-empty input is a harmless no-op.
#[cfg(windows)]
pub fn send_backspaces(hwnd: isize, n: usize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_BACK;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        std::thread::sleep(std::time::Duration::from_millis(60));
        for _ in 0..n {
            tap_key(VK_BACK);
        }
    }
}

#[cfg(not(windows))]
pub fn send_backspaces(_hwnd: isize, _n: usize) {}
```

Note: `char::encode_utf16(&mut buf)` returns `&mut [u16]` — iterate it as shown. `tap_key` already exists (private, same file) — these fns live in the same module so they can call it.

- [ ] **Step 4: Run tests**

Run: `cargo test -p foreground`
Expected: all PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): draft capture, append typing, and backspace-undo keystroke helpers"
```

---

### Task 5: History-tail parsing + clarifications block (pure core of `enhance.rs`)

**Files:**
- Create: `app/src-tauri/src/enhance.rs` (pure parts + tests only; orchestration lands in Task 6)
- Modify: `app/src-tauri/src/lib.rs` (add `mod enhance;`)

**Interfaces:**
- Produces:
  - `enhance::latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64) -> Option<String>` — the `display` of the LAST line whose `timestamp >= since_epoch_ms`.
  - `enhance::clarifications_block(answers: &[(String, String)]) -> String` — `"\n\nClarifications: key = answer; key2 = answer2."`; empty string for no answers; keys/answers flattened to single-line.
  - `enhance::MAX_BLOCK_CHARS: usize = 400` — blocks longer than this are refused (typing burst cap).

- [ ] **Step 1: Write the failing tests** — `app/src-tauri/src/enhance.rs`:

```rust
//! Prompt clarifier: capture the Claude Code draft, Q&A the vague points, append the answers.
//! Pure parsing/formatting here is unit-tested; Win32 keystrokes live in `foreground`.

/// Longest clarifications block we will type (keystroke-burst / undo sanity cap).
pub const MAX_BLOCK_CHARS: usize = 400;

/// The `display` text of the newest history.jsonl entry at/after `since_epoch_ms`.
/// `jsonl_tail` is the tail of the file (one JSON object per line); unparseable lines skip.
pub fn latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64) -> Option<String> {
    todo!()
}

/// Build the appended block: `\n\nClarifications: key = answer; ...` — or "" when empty.
pub fn clarifications_block(answers: &[(String, String)]) -> String {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = concat!(
        r#"{"display":"older draft","pastedContents":{},"timestamp":100,"project":"C:\\p","sessionId":"s"}"#, "\n",
        r#"not json at all"#, "\n",
        r#"{"display":"the draft [Image #1]","pastedContents":{},"timestamp":2000,"project":"C:\\p","sessionId":"s"}"#, "\n",
    );

    #[test]
    fn picks_newest_entry_at_or_after_cutoff() {
        assert_eq!(latest_draft_since(LINES, 1500).as_deref(), Some("the draft [Image #1]"));
        assert_eq!(latest_draft_since(LINES, 2000).as_deref(), Some("the draft [Image #1]"));
    }

    #[test]
    fn none_when_nothing_new_or_input_empty() {
        assert!(latest_draft_since(LINES, 3000).is_none());
        assert!(latest_draft_since("", 0).is_none());
        assert!(latest_draft_since("garbage\nmore garbage", 0).is_none());
    }

    #[test]
    fn last_matching_line_wins() {
        let two = format!("{}{}\n",
            r#"{"display":"first","pastedContents":{},"timestamp":500,"project":"p","sessionId":"s"}"#.to_owned() + "\n",
            r#"{"display":"second","pastedContents":{},"timestamp":600,"project":"p","sessionId":"s"}"#);
        assert_eq!(latest_draft_since(&two, 400).as_deref(), Some("second"));
    }

    #[test]
    fn block_formats_pairs_and_flattens_newlines() {
        let b = clarifications_block(&[
            ("timer duration".into(), "30 s".into()),
            ("trigger\nbutton".into(), "MB4".into()),
        ]);
        assert_eq!(b, "\n\nClarifications: timer duration = 30 s; trigger button = MB4.");
    }

    #[test]
    fn block_empty_for_no_answers_and_skips_blank_answers() {
        assert_eq!(clarifications_block(&[]), "");
        assert_eq!(clarifications_block(&[("k".into(), "  ".into())]), "");
    }
}
```

- [ ] **Step 2: Add `mod enhance;` to `app/src-tauri/src/lib.rs`** (with the other `mod` lines), then run to verify failure:

Run: `cargo test -p app latest_draft`
Expected: FAIL — `todo!()` panics (or compile error).

- [ ] **Step 3: Implement the two functions**

```rust
pub fn latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64) -> Option<String> {
    jsonl_tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        (v["timestamp"].as_u64()? >= since_epoch_ms)
            .then(|| v["display"].as_str().map(String::from))
            .flatten()
    })
}

pub fn clarifications_block(answers: &[(String, String)]) -> String {
    let one_line = |s: &str| -> String {
        s.chars().map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let parts: Vec<String> = answers.iter()
        .filter_map(|(k, a)| {
            let (k, a) = (one_line(k), one_line(a));
            (!k.is_empty() && !a.is_empty()).then(|| format!("{k} = {a}"))
        })
        .collect();
    if parts.is_empty() { return String::new(); }
    format!("\n\nClarifications: {}.", parts.join("; "))
}
```

(`.rev().find_map(...)` scans newest-first, so "last matching line wins" needs no extra logic.)

- [ ] **Step 4: Run tests**

Run: `cargo test -p app`
Expected: all PASS (existing turn_cache tests included).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/enhance.rs app/src-tauri/src/lib.rs
git commit -m "feat(app): history-tail draft capture parsing + clarifications block builder"
```

---

### Task 6: Enhance orchestration, Tauri commands, window plumbing

**Files:**
- Modify: `app/src-tauri/src/enhance.rs` (orchestration below the pure parts)
- Modify: `app/src-tauri/src/settings_window.rs` (2 new `AppState` fields)
- Modify: `app/src-tauri/src/lib.rs` (manage fields, register commands, warm-up)
- Modify: `app/src-tauri/tauri.conf.json` (new `enhance` window)
- Create: `app/src-tauri/capabilities/enhance.json`
- Create: `app/enhance.html`
- Modify: `app/vite.config.ts` (rollup input `enhance: "enhance.html"`)
- Modify: `app/src-tauri/src/presenter.rs` (clear undo on new turn in `observe`)

**Interfaces:**
- Consumes: `foreground::{capture_draft_keys, type_append, send_backspaces, backspace_count, window_title}`, `suggest::{find_vague_points, VaguePoint}`, `settings_window::{AppState, endpoint_from}`, `crate::position_box_at_cursor`, Task 5's pure fns.
- Produces (used by Tasks 7-8):
  - `AppState.enhance: Mutex<Option<enhance::EnhanceSession>>` where `pub struct EnhanceSession { pub hwnd: isize, pub points: Vec<suggest::VaguePoint>, pub positioned: bool }`
  - `AppState.enhance_undo: Mutex<Option<(isize, usize)>>` (hwnd, backspace count)
  - `enhance::has_undo(app) -> bool`, `enhance::start(app: &AppHandle, hwnd: isize)`
  - Tauri commands: `enhance_start`, `enhance_ready(width: f64, height: f64)`, `enhance_finish(answers: Vec<Option<String>>)`, `enhance_cancel`, `enhance_undo_apply`, `enhance_warm_done`
  - Webview events on the `enhance` window: `ma://enhance` with payload `{ phase: "busy"|"info"|"cards", label?, points?, theme, textScale }`

- [ ] **Step 1: Window plumbing.** `tauri.conf.json` — append to `app.windows` (focusable on purpose: it has a text input; the palette's `"focus": false` pattern does NOT apply here):

```json
      {
        "label": "enhance",
        "url": "enhance.html",
        "width": 380,
        "height": 200,
        "decorations": false,
        "transparent": true,
        "shadow": false,
        "alwaysOnTop": true,
        "skipTaskbar": true,
        "resizable": false,
        "visible": false
      }
```

`app/src-tauri/capabilities/enhance.json`:

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "enhance",
  "description": "Capability for the prompt-clarifier Q&A window",
  "windows": ["enhance"],
  "permissions": ["core:default"]
}
```

`app/enhance.html`:

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Enhance prompt</title>
  </head>
  <body>
    <div id="enhance-root"></div>
    <script type="module" src="/src/enhance.ts"></script>
  </body>
</html>
```

`app/vite.config.ts` — add `enhance: "enhance.html"` to `rollupOptions.input`.

- [ ] **Step 2: AppState fields.** In `settings_window.rs` `AppState`:

```rust
    /// Active prompt-clarifier session (None = no Q&A in progress). Holds the captured VS Code
    /// hwnd, the points being asked, and whether the window has been positioned yet.
    pub enhance: Mutex<Option<crate::enhance::EnhanceSession>>,
    /// Last applied enhancement, as (hwnd, backspace count) — the exact inverse of the typed
    /// block. Cleared on use and on the next Stop turn.
    pub enhance_undo: Mutex<Option<(isize, usize)>>,
```

In `lib.rs`'s `.manage(settings_window::AppState { ... })` add:

```rust
            enhance: std::sync::Mutex::new(None),
            enhance_undo: std::sync::Mutex::new(None),
```

- [ ] **Step 3: Orchestration** — append to `app/src-tauri/src/enhance.rs`:

```rust
use crate::settings_window::AppState;
use serde_json::json;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

pub struct EnhanceSession {
    pub hwnd: isize,
    pub points: Vec<suggest::VaguePoint>,
    /// Position the window at the cursor only on the FIRST enhance_ready of a session; later
    /// re-measures (per-card) only resize in place, so the window can't chase the cursor.
    pub positioned: bool,
}

pub fn has_undo(app: &AppHandle) -> bool {
    app.state::<AppState>().enhance_undo.lock().unwrap().is_some()
}

fn emit(app: &AppHandle, payload: serde_json::Value) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("enhance") {
            let _ = win.emit("ma://enhance", payload);
        }
    });
}

fn hide_window(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("enhance") {
            let _ = win.hide();
        }
    });
}

fn theme_bits(app: &AppHandle) -> (String, f64) {
    let st = app.state::<AppState>();
    let cfg = st.config.lock().unwrap();
    (cfg.theme.clone(), cfg.text_scale)
}

/// Show an informational terminal state (auto-dismissed by the frontend after a beat).
fn finish_with_info(app: &AppHandle, label: &str) {
    let (theme, text_scale) = theme_bits(app);
    emit(app, json!({ "phase": "info", "label": label, "theme": theme, "textScale": text_scale }));
}

/// Kick off a clarifier session against the VS Code window `hwnd`. Runs fully in the
/// background; every failure path clears the session and degrades to an info state.
pub fn start(app: &AppHandle, hwnd: isize) {
    let st = app.state::<AppState>();
    {
        let mut session = st.enhance.lock().unwrap();
        if session.is_some() { return; } // one at a time
        *session = Some(EnhanceSession { hwnd, points: Vec::new(), positioned: false });
    }
    let (theme, text_scale) = theme_bits(app);
    emit(app, json!({ "phase": "busy", "label": "reading your prompt…", "theme": theme, "textScale": text_scale }));

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let since_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        // Esc Esc (save draft to history) + Up (restore). Blocking sleeps → blocking pool.
        let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_draft_keys(hwnd)).await;

        // Poll ~3s for the new history entry.
        let history = dirs::home_dir().map(|h| h.join(".claude").join("history.jsonl"));
        let mut draft: Option<String> = None;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let Some(path) = history.as_ref() else { break };
            if let Ok(s) = std::fs::read_to_string(path) {
                let tail: String = s.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev()
                    .collect::<Vec<_>>().join("\n");
                if let Some(d) = latest_draft_since(&tail, since_ms) {
                    draft = Some(d);
                    break;
                }
            }
        }
        let Some(draft) = draft else {
            // Likely an EMPTY input: Esc Esc there opens Claude Code's rewind menu — close it.
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_esc(hwnd)).await;
            eprintln!("mouse-alerts: enhance capture timed out (no history entry)");
            *app2.state::<AppState>().enhance.lock().unwrap() = None;
            finish_with_info(&app2, "Couldn't grab the prompt");
            return;
        };

        // Context + endpoint from state; LLM analysis.
        let (ep, max_q, exchanges) = {
            let st = app2.state::<AppState>();
            let title = foreground::window_title(hwnd);
            let turns = st.turns.lock().unwrap();
            let exchanges = turns.resolve_project(title.as_deref())
                .and_then(|p| turns.get(&p).map(|e| e.recent_messages.clone()))
                .unwrap_or_default();
            let cfg = st.config.lock().unwrap();
            (crate::settings_window::endpoint_from(&cfg.quick_reply.ai),
             cfg.quick_reply.enhance.max_questions, exchanges)
        };
        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "busy", "label": "looking for gaps…", "theme": theme, "textScale": text_scale }));
        let points = match suggest::find_vague_points(&ep, &draft, &exchanges, max_q).await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("mouse-alerts: enhance analysis failed: {e}");
                Vec::new() // degrade to "nothing found" — never an error state
            }
        };
        if points.is_empty() {
            *app2.state::<AppState>().enhance.lock().unwrap() = None;
            finish_with_info(&app2, "Nothing vague found ✓");
            return;
        }
        {
            let st = app2.state::<AppState>();
            let mut session = st.enhance.lock().unwrap();
            match session.as_mut() {
                Some(s) => s.points = points.clone(),
                None => return, // cancelled meanwhile
            }
        }
        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "cards", "points": points, "theme": theme, "textScale": text_scale }));
    });
}

/// Palette row clicked: read the palette's captured target BEFORE dismissing (dismiss clears
/// it — same ordering as `pick_reply`), then start the session.
#[tauri::command]
pub fn enhance_start(app: AppHandle) {
    let hwnd = *app.state::<AppState>().reply_hwnd.lock().unwrap();
    crate::palette::dismiss(&app);
    if let Some(h) = hwnd {
        start(&app, h);
    }
}

/// Frontend measured a state render: size to content; position at the cursor only once per
/// session (see EnhanceSession.positioned), then show + focus.
#[tauri::command]
pub fn enhance_ready(app: AppHandle, width: f64, height: f64) {
    let first = {
        let st = app.state::<AppState>();
        let mut session = st.enhance.lock().unwrap();
        match session.as_mut() {
            Some(s) if !s.positioned => { s.positioned = true; true }
            Some(_) => false,
            None => true, // info-only states (no session) still need placing
        }
    };
    if let Some(win) = app.get_webview_window("enhance") {
        let _ = win.set_size(tauri::LogicalSize::new(width.max(120.0), height.max(60.0)));
        if first {
            crate::position_box_at_cursor(&app, &win, Some((-6.0, height + 6.0)));
        }
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.set_always_on_top(true);
    }
}

/// All cards answered (each entry: Some(answer) or None for skipped, in point order):
/// build the block, type it into the captured window, remember the exact undo.
#[tauri::command]
pub fn enhance_finish(app: AppHandle, answers: Vec<Option<String>>) {
    hide_window(&app);
    let session = app.state::<AppState>().enhance.lock().unwrap().take();
    let Some(session) = session else { return };
    let pairs: Vec<(String, String)> = session.points.iter().zip(answers)
        .filter_map(|(p, a)| a.map(|a| (p.key.clone(), a)))
        .collect();
    let block = clarifications_block(&pairs);
    if block.is_empty() || block.chars().count() > MAX_BLOCK_CHARS {
        if !block.is_empty() {
            eprintln!("mouse-alerts: enhance block over {MAX_BLOCK_CHARS} chars, refusing to type");
        }
        return;
    }
    let n = foreground::backspace_count(&block);
    let hwnd = session.hwnd;
    // Window-still-alive guard: a dead hwnd would make SetForegroundWindow fail and the
    // keystrokes land in whatever HAS focus. GetWindowText on a dead handle yields None.
    if foreground::window_title(hwnd).is_none() {
        eprintln!("mouse-alerts: enhance target window gone, aborting type-back");
        return;
    }
    tauri::async_runtime::spawn(async move {
        let block2 = block.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || foreground::type_append(hwnd, &block2)).await;
        *app.state::<AppState>().enhance_undo.lock().unwrap() = Some((hwnd, n));
    });
}

/// Esc / info-state timeout / user closed: drop the session, hide the window, draft untouched.
#[tauri::command]
pub fn enhance_cancel(app: AppHandle) {
    *app.state::<AppState>().enhance.lock().unwrap() = None;
    hide_window(&app);
}

/// Palette "Undo enhance" row: replay the exact backspaces. One-shot — state clears on use.
#[tauri::command]
pub fn enhance_undo_apply(app: AppHandle) {
    crate::palette::dismiss(&app);
    let undo = app.state::<AppState>().enhance_undo.lock().unwrap().take();
    if let Some((hwnd, n)) = undo {
        if foreground::window_title(hwnd).is_none() {
            eprintln!("mouse-alerts: enhance undo target window gone, aborting");
            return;
        }
        tauri::async_runtime::spawn(async move {
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::send_backspaces(hwnd, n)).await;
        });
    }
}

/// Warm-up handshake (same pattern as palette_warm_done).
#[tauri::command]
pub fn enhance_warm_done(app: AppHandle) {
    if let Some(win) = app.get_webview_window("enhance") {
        let _ = win.hide();
    }
}
```

Also add to `crates/foreground/src/lib.rs` (used by the timeout path above — a single Esc to close the rewind menu that Esc Esc opens on an EMPTY input):

```rust
/// Best-effort: focus `hwnd` and press Esc once (closes a dialog our Esc Esc may have opened
/// when the input turned out to be empty).
#[cfg(windows)]
pub fn capture_esc(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void));
        std::thread::sleep(std::time::Duration::from_millis(60));
        tap_key(VK_ESCAPE);
    }
}

#[cfg(not(windows))]
pub fn capture_esc(_hwnd: isize) {}
```

- [ ] **Step 4: Register + warm up.** In `lib.rs` `invoke_handler` add:

```rust
            enhance::enhance_start,
            enhance::enhance_ready,
            enhance::enhance_finish,
            enhance::enhance_cancel,
            enhance::enhance_undo_apply,
            enhance::enhance_warm_done,
```

In `setup()` after the palette warm-up block, add the same warm-up for `enhance`:

```rust
            // Warm up the enhance window's WebView2 (same reason as box/palette).
            if let Some(win) = app.get_webview_window("enhance") {
                let _ = win.set_position(PhysicalPosition::new(-32000, -32000));
                let _ = win.show();
            }
```

- [ ] **Step 5: Clear undo on new turns.** In `presenter.rs`, inside `observe` (right where `spawn_suggestion_generation` is called after `record_turn`), add:

```rust
        // A new turn means the enhanced draft was submitted (or abandoned) — the undo no
        // longer maps onto what's in the input box.
        *self.app.state::<crate::settings_window::AppState>().enhance_undo.lock().unwrap() = None;
```

- [ ] **Step 6: Verify compile + tests**

Run: `cargo test -p app -p foreground` then `cd app && npx tsc --noEmit`
Expected: PASS / clean. (The enhance window 404s its JS until Task 7 — fine, nothing references it at runtime yet.)

- [ ] **Step 7: Commit**

```bash
git add app/src-tauri/src/enhance.rs app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs app/src-tauri/src/presenter.rs app/src-tauri/tauri.conf.json app/src-tauri/capabilities/enhance.json app/enhance.html app/vite.config.ts crates/foreground/src/lib.rs
git commit -m "feat(app): prompt-clarifier orchestration, commands, and enhance window plumbing"
```

---

### Task 7: Enhance window frontend

**Files:**
- Create: `app/src/enhance-ui.ts` (pure builders)
- Create: `app/src/enhance-ui.test.ts`
- Create: `app/src/enhance.ts` (wiring)
- Create: `app/src/enhance.css`

**Interfaces:**
- Consumes: `ma://enhance` payloads from Task 6; commands `enhance_ready`, `enhance_finish`, `enhance_cancel`, `enhance_warm_done`. `escapeHtml` from `./escape`.
- Produces: `enhance-ui.ts` exports `type VaguePoint = { point: string; key: string; options: string[] }`, `buildStatus(label: string, spinner: boolean): HTMLElement`, `buildCard(p: VaguePoint, index: number, total: number): HTMLElement`.

- [ ] **Step 1: Write the failing tests** — `app/src/enhance-ui.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { buildCard, buildStatus } from "./enhance-ui";

const point = { point: "How long should the timer run?", key: "timer duration", options: ["3 s", "5 s"] };

describe("buildCard", () => {
  it("renders question, progress, one button per option, input, and skip", () => {
    const el = buildCard(point, 1, 3);
    expect(el.querySelector(".eh-question")!.textContent).toBe("How long should the timer run?");
    expect(el.querySelector(".eh-progress")!.textContent).toBe("2 of 3");
    const opts = [...el.querySelectorAll<HTMLButtonElement>(".eh-option")];
    expect(opts.map((b) => b.textContent)).toEqual(["3 s", "5 s"]);
    expect(el.querySelector("input.eh-custom")).not.toBeNull();
    expect(el.querySelector(".eh-skip")).not.toBeNull();
  });

  it("escapes html in point text and options", () => {
    const el = buildCard({ point: "<b>x</b>", key: "k", options: ["<i>o</i>", "b"] }, 0, 1);
    expect(el.querySelector(".eh-question")!.innerHTML).toContain("&lt;b&gt;");
    expect(el.querySelector(".eh-option")!.innerHTML).toContain("&lt;i&gt;");
  });
});

describe("buildStatus", () => {
  it("renders the label, with a spinner only when asked", () => {
    const busy = buildStatus("reading your prompt…", true);
    expect(busy.textContent).toContain("reading your prompt…");
    expect(busy.querySelector(".eh-spinner")).not.toBeNull();
    expect(buildStatus("Nothing vague found ✓", false).querySelector(".eh-spinner")).toBeNull();
  });
});
```

- [ ] **Step 2: Run to verify failure**

Run: `cd app && npx vitest run enhance-ui`
Expected: FAIL — module not found.

- [ ] **Step 3: Implement `enhance-ui.ts`**

```ts
// Pure builders for the prompt-clarifier Q&A window. enhance.ts wires events + state.
import { escapeHtml } from "./escape";

export type VaguePoint = { point: string; key: string; options: string[] };

export function buildStatus(label: string, spinner: boolean): HTMLElement {
  const root = document.createElement("div");
  root.className = "eh-card eh-status";
  root.innerHTML =
    (spinner ? `<span class="eh-spinner"></span>` : "") +
    `<span class="eh-label">${escapeHtml(label)}</span>`;
  return root;
}

export function buildCard(p: VaguePoint, index: number, total: number): HTMLElement {
  const root = document.createElement("div");
  root.className = "eh-card";
  root.innerHTML =
    `<div class="eh-head"><span class="eh-key">${escapeHtml(p.key)}</span>` +
    `<span class="eh-progress">${index + 1} of ${total}</span></div>` +
    `<div class="eh-question">${escapeHtml(p.point)}</div>` +
    `<div class="eh-options">` +
    p.options.map((o) => `<button class="eh-option" type="button">${escapeHtml(o)}</button>`).join("") +
    `</div>` +
    `<div class="eh-foot">` +
    `<input class="eh-custom" type="text" placeholder="or type your own + Enter" />` +
    `<button class="eh-skip" type="button">skip</button>` +
    `</div>`;
  return root;
}
```

- [ ] **Step 4: Run tests**

Run: `cd app && npx vitest run enhance-ui`
Expected: PASS.

- [ ] **Step 5: Implement `enhance.ts`** (wiring; mirrors `palette.ts` structure):

```ts
import "./theme.css";
import "./enhance.css";
import { buildCard, buildStatus, type VaguePoint } from "./enhance-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("enhance-root")!;

let points: VaguePoint[] = [];
let answers: (string | null)[] = [];
let current = 0;
let infoTimer: number | undefined;

function measure() {
  const card = root.firstElementChild as HTMLElement | null;
  if (!card) return;
  const PAD = 10;
  requestAnimationFrame(() => {
    const r = card.getBoundingClientRect();
    invoke("enhance_ready", { width: Math.ceil(r.width) + PAD * 2, height: Math.ceil(r.height) + PAD * 2 });
  });
}

function showCard() {
  if (current >= points.length) {
    invoke("enhance_finish", { answers });
    points = [];
    return;
  }
  const card = buildCard(points[current], current, points.length);
  root.replaceChildren(card);
  card.querySelector<HTMLInputElement>(".eh-custom")!.focus();
  measure();
}

function answer(value: string | null) {
  answers[current] = value;
  current += 1;
  showCard();
}

type Payload = { phase: "busy" | "info" | "cards"; label?: string; points?: VaguePoint[]; theme?: string; textScale?: number };

listen<Payload>("ma://enhance", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  window.clearTimeout(infoTimer);
  if (e.payload.phase === "cards") {
    points = e.payload.points ?? [];
    answers = points.map(() => null);
    current = 0;
    showCard();
    return;
  }
  root.replaceChildren(buildStatus(e.payload.label ?? "", e.payload.phase === "busy"));
  measure();
  if (e.payload.phase === "info") {
    infoTimer = window.setTimeout(() => invoke("enhance_cancel"), 1800);
  }
});

root.addEventListener("click", (ev) => {
  const t = ev.target as HTMLElement;
  const opt = t.closest<HTMLButtonElement>(".eh-option");
  if (opt) return answer(opt.textContent || "");
  if (t.closest(".eh-skip")) return answer(null);
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") {
    points = [];
    invoke("enhance_cancel");
    return;
  }
  if (ev.key === "Enter") {
    const input = root.querySelector<HTMLInputElement>(".eh-custom");
    if (input && document.activeElement === input && input.value.trim()) {
      answer(input.value.trim());
    }
  }
});

invoke("enhance_warm_done").catch(() => {});
```

- [ ] **Step 6: `enhance.css`** — follow `palette.css`'s neon-card look (same variables from `theme.css`); the essentials:

```css
body { margin: 0; padding: 10px; background: transparent; overflow: hidden;
  font-family: "Segoe UI", system-ui, sans-serif; user-select: none; }
.eh-card { display: flex; flex-direction: column; gap: 8px; min-width: 260px; max-width: 360px;
  padding: 12px 14px; border-radius: 12px; background: var(--card-bg, rgba(24, 26, 32, 0.96));
  border: 1px solid var(--card-border, rgba(120, 220, 232, 0.35));
  box-shadow: 0 6px 24px rgba(0, 0, 0, 0.5); color: var(--fg, #e8eaf0); }
.eh-status { flex-direction: row; align-items: center; gap: 10px; min-width: 180px; }
.eh-head { display: flex; justify-content: space-between; align-items: baseline; }
.eh-key { font-size: 0.78rem; text-transform: uppercase; letter-spacing: 0.06em;
  color: var(--accent, #7adce8); }
.eh-progress { font-size: 0.75rem; opacity: 0.6; }
.eh-question { font-size: 0.95rem; line-height: 1.35; }
.eh-options { display: flex; flex-wrap: wrap; gap: 6px; }
.eh-option { padding: 6px 10px; border-radius: 8px; border: 1px solid rgba(120, 220, 232, 0.3);
  background: rgba(120, 220, 232, 0.08); color: inherit; cursor: pointer; font-size: 0.88rem; }
.eh-option:hover { background: rgba(120, 220, 232, 0.22); }
.eh-foot { display: flex; gap: 6px; }
.eh-custom { flex: 1; padding: 6px 8px; border-radius: 8px; border: 1px solid rgba(255,255,255,0.15);
  background: rgba(255, 255, 255, 0.06); color: inherit; font-size: 0.88rem; }
.eh-skip { padding: 6px 10px; border-radius: 8px; border: none; background: transparent;
  color: inherit; opacity: 0.55; cursor: pointer; }
.eh-skip:hover { opacity: 1; }
.eh-spinner { width: 14px; height: 14px; border-radius: 50%;
  border: 2px solid rgba(120, 220, 232, 0.25); border-top-color: var(--accent, #7adce8);
  animation: eh-spin 0.8s linear infinite; }
@keyframes eh-spin { to { transform: rotate(360deg); } }
```

- [ ] **Step 7: Typecheck + all frontend tests**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: clean / all PASS.

- [ ] **Step 8: Commit**

```bash
git add app/src/enhance-ui.ts app/src/enhance-ui.test.ts app/src/enhance.ts app/src/enhance.css
git commit -m "feat(app): prompt-clarifier Q&A window frontend"
```

---

### Task 8: Palette integration (Enhance / Undo rows)

**Files:**
- Modify: `app/src-tauri/src/palette.rs` (payload flags + early-return)
- Modify: `app/src/palette-ui.ts` + `app/src/palette-ui.test.ts`
- Modify: `app/src/palette.ts` (click routing)
- Modify: `app/src/palette.css` (row styling)

**Interfaces:**
- Consumes: Task 6's `enhance::has_undo`, commands `enhance_start` / `enhance_undo_apply`; `cfg.quick_reply.enhance.enabled`, `cfg.quick_reply.ai.enabled`.
- Produces: `ma://palette` payload gains `canEnhance: bool`, `canUndo: bool`; `buildPalette(responses: string[], ai: string[], extras?: { canEnhance: boolean; canUndo: boolean }): HTMLElement` renders rows `✨ Enhance prompt…` (`.qr-item.qr-enhance`) and `↩ Undo enhance` (`.qr-item.qr-undo`).

- [ ] **Step 1: Write the failing frontend tests** — append to `app/src/palette-ui.test.ts`:

```ts
describe("enhance rows", () => {
  it("renders enhance and undo rows only when flagged", () => {
    const none = buildPalette(["a"], []);
    expect(none.querySelector(".qr-enhance")).toBeNull();
    expect(none.querySelector(".qr-undo")).toBeNull();
    const both = buildPalette(["a"], [], { canEnhance: true, canUndo: true });
    expect(both.querySelector(".qr-enhance")!.textContent).toContain("Enhance prompt");
    expect(both.querySelector(".qr-undo")!.textContent).toContain("Undo enhance");
  });

  it("renders enhance-only palette with no replies", () => {
    const el = buildPalette([], [], { canEnhance: true, canUndo: false });
    expect(el.querySelectorAll(".qr-item").length).toBe(1);
  });
});
```

(Match the existing import/describe style already in that file; import `buildPalette` the same way the existing tests do.)

- [ ] **Step 2: Run to verify failure**

Run: `cd app && npx vitest run palette-ui`
Expected: FAIL — third argument not accepted / rows missing.

- [ ] **Step 3: Implement `palette-ui.ts`** — replace `buildPalette`:

```ts
export function buildPalette(
  responses: string[],
  ai: string[] = [],
  extras: { canEnhance: boolean; canUndo: boolean } = { canEnhance: false, canUndo: false },
): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-palette";
  root.innerHTML =
    responses.map((r) => item(r)).join("") +
    (ai.length
      ? `<div class="qr-ai-head">AI suggestions</div>` + ai.map((r) => item(r, " qr-ai")).join("")
      : "") +
    (extras.canUndo ? item("↩ Undo enhance", " qr-undo") : "") +
    (extras.canEnhance ? item("✨ Enhance prompt…", " qr-enhance") : "");
  return root;
}
```

- [ ] **Step 4: `palette.ts`** — pass the flags through and route the clicks. Extend the `shown` state and listener:

```ts
let shown: { responses: string[]; ai: string[]; canEnhance: boolean; canUndo: boolean } | null = null;
```

In the `ma://palette` listener:

```ts
  shown = {
    responses: e.payload.responses,
    ai: e.payload.ai ?? [],
    canEnhance: (e.payload as { canEnhance?: boolean }).canEnhance ?? false,
    canUndo: (e.payload as { canUndo?: boolean }).canUndo ?? false,
  };
```

In `render()`: `const palette = buildPalette(shown.responses, shown.ai, { canEnhance: shown.canEnhance, canUndo: shown.canUndo });`

In the click handler, before the `pick_reply` call:

```ts
  if (btn.classList.contains("qr-enhance")) { shown = null; invoke("enhance_start"); return; }
  if (btn.classList.contains("qr-undo")) { shown = null; invoke("enhance_undo_apply"); return; }
```

- [ ] **Step 5: `palette.rs`** — in `request_show`, read the flags inside the existing state lock (add to the tuple):

```rust
    let can_enhance = {
        let cfg = st.config.lock().unwrap();
        cfg.quick_reply.enhance.enabled && cfg.quick_reply.ai.enabled
    };
```

(fold into the existing lock scope rather than re-locking), plus after the lock scope:

```rust
    let can_undo = crate::enhance::has_undo(app);
```

Change the early return to:

```rust
    if responses.is_empty() && ai.is_empty() && !can_enhance && !can_undo {
        return;
    }
```

And extend the payload:

```rust
    let payload = json!({ "responses": responses, "ai": ai, "theme": theme, "textScale": text_scale,
                          "canEnhance": can_enhance, "canUndo": can_undo });
```

- [ ] **Step 6: `palette.css`** — style the rows distinctly (accent tint, top separator):

```css
.qr-enhance, .qr-undo { border-top: 1px solid rgba(255, 255, 255, 0.12); margin-top: 4px;
  color: var(--accent, #7adce8); }
```

- [ ] **Step 7: Run everything**

Run: `cd app && npx vitest run && npx tsc --noEmit` then `cargo test -p app`
Expected: all PASS / clean.

- [ ] **Step 8: Commit**

```bash
git add app/src-tauri/src/palette.rs app/src/palette-ui.ts app/src/palette-ui.test.ts app/src/palette.ts app/src/palette.css
git commit -m "feat(app): Enhance prompt / Undo enhance palette rows"
```

---

### Task 9: Settings toggle

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (`apply_setting` key + `quick_replies_json`)
- Modify: `app/src/settings.ts` (toggle in the Quick Replies page)

**Interfaces:**
- Consumes: existing `set_setting` command path (snake_case keys), `get_quick_replies`.
- Produces: `apply_setting` key `"enhance_enabled"` → `cfg.quick_reply.enhance.enabled`; `quick_replies_json` gains `"enhance": { "enabled": bool }`.

- [ ] **Step 1: Write the failing tests** — append to `settings_window.rs` tests:

```rust
    #[test]
    fn apply_setting_handles_enhance_enabled() {
        let mut cfg = classify::Config::default();
        assert!(apply_setting(&mut cfg, "enhance_enabled", &serde_json::json!(true)));
        assert!(cfg.quick_reply.enhance.enabled);
    }

    #[test]
    fn quick_replies_json_includes_enhance() {
        let mut cfg = classify::Config::default();
        cfg.quick_reply.enhance.enabled = true;
        let v = quick_replies_json(&cfg);
        assert_eq!(v["enhance"]["enabled"], serde_json::json!(true));
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p app enhance`
Expected: the two new tests FAIL.

- [ ] **Step 3: Implement.** In `apply_setting`'s match (before `_ =>`):

```rust
        "enhance_enabled" => { if let Some(b) = value.as_bool() { cfg.quick_reply.enhance.enabled = b; } }
```

In `quick_replies_json`, add to the `json!` object:

```rust
        "enhance": { "enabled": qr.enhance.enabled },
```

- [ ] **Step 4: Frontend toggle.** In `app/src/settings.ts`, find the Quick Replies page section (search for where `get_quick_replies` / `set_quick_replies` are wired). Add a toggle row using the page's existing `.sp-toggle` switch markup pattern (copy the adjacent AI-enable toggle's row verbatim and adapt): label **"Enhance prompt (MB5 row)"**, sublabel *"Clarify vague prompts with the local AI before sending"*, checked from `qr.enhance.enabled`, and on change:

```ts
invoke("set_setting", { key: "enhance_enabled", value: checked });
```

Follow the exact DOM/wiring pattern of the neighboring toggles in that page — do not invent a new switch style (the `gm-switch`/`.sp-toggle` CSS ordering in that file is load-bearing; see CLAUDE.md).

- [ ] **Step 5: Run everything**

Run: `cargo test -p app` and `cd app && npx vitest run && npx tsc --noEmit`
Expected: all PASS / clean.

- [ ] **Step 6: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src/settings.ts
git commit -m "feat(app): enhance-prompt settings toggle"
```

---

### Task 10: Full verification, rebuild, manual E2E, docs

**Files:**
- Modify: `CLAUDE.md` (new subsection under Quick Replies)
- Test: whole workspace + live daemon

- [ ] **Step 1: Full automated pass**

Run (repo root): `cargo test` — all crates PASS.
Run: `cd app && npx vitest run && npx tsc --noEmit` — PASS / clean.

- [ ] **Step 2: Rebuild + relaunch the daemon**

```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
Start-Process "..\target\release\app.exe"
```

(NEVER bare `cargo build --release` for the app — dev-mode webview, blank UI.)

- [ ] **Step 3: Manual E2E** (needs LM Studio running: `lms server start`, AI enabled in the panel, and the new Enhance toggle ON). In a Claude Code terminal in VS Code:
  1. Type a deliberately vague draft (e.g. "add a timer to the popup and a shortcut to clear it") — do NOT press Enter. Press MB5 → click "✨ Enhance prompt…".
  2. Verify: input flashes (Esc Esc + Up), draft restored intact; Q&A cards appear at the cursor; option clicks, free-text + Enter, and skip all advance; Esc cancels with the draft untouched.
  3. Answer the cards → verify the `Clarifications:` block appears appended after a blank line, nothing was submitted, and the draft above it is byte-identical.
  4. **NEWLINE_BACKSPACES check:** press MB5 → "↩ Undo enhance". The input must be EXACTLY the original draft. If leftover characters remain (or too many were deleted), the `\`+Enter quick-escape left a different char count than assumed — adjust `foreground::NEWLINE_BACKSPACES` (and its test) accordingly, rebuild, re-verify.
  5. Image safety: paste an image into a draft, enhance, answer, submit — confirm the image is delivered.
  6. Empty-input edge: press MB5 → Enhance with an EMPTY input — verify the "Couldn't grab the prompt" state and that no rewind menu is left open in the terminal.
  7. `game_mode` ON: verify Enhance still works (explicit user action, intentionally not suppressed).

- [ ] **Step 4: Document.** Add to `CLAUDE.md` under the Quick Replies section:

```markdown
**Prompt clarifier ("Enhance prompt"):** an MB5 palette row (shown when `quick_reply.enhance.enabled`
AND the AI endpoint is enabled) that captures the current Claude Code draft, has the local LLM list
underspecified decisions (2-6 candidate answers each), walks the user through them in a focusable
Q&A window (`app/src-tauri/src/enhance.rs` + `app/src/enhance.ts`), and APPENDS the answers as a
`Clarifications:` block — the raw draft text and its `[Image #N]` chips are never rewritten.
Capture = `Esc Esc` (Claude Code saves the draft to `~/.claude/history.jsonl`) + `Up` (restores it,
image chips included); the daemon tails the jsonl for the new entry. Newlines are typed as `\` +
Enter (Ctrl+J is eaten by VS Code). Undo = a palette row replaying the exact backspace count
(`foreground::backspace_count`; `NEWLINE_BACKSPACES` is the calibration knob), cleared on use or on
the project's next Stop turn. Explicitly user-initiated, so NOT suppressed by `game_mode`. All
failures degrade silently (stderr only): capture timeout shows "Couldn't grab the prompt" (plus a
best-effort Esc, since Esc Esc on an empty input opens Claude Code's rewind menu); LLM failure
shows "Nothing vague found".
```

- [ ] **Step 5: Commit**

```bash
git add CLAUDE.md
git commit -m "docs: prompt clarifier reference in CLAUDE.md"
```
