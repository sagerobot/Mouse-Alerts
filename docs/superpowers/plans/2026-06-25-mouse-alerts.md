# Mouse Alerts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Tauri tray app that replaces Claude Code's terminal approval prompt with a floating box at the mouse cursor — visible over fullscreen video — so the user never misses an approval, with dangerous actions highlighted and no auto-approval ever.

**Architecture:** A Cargo workspace. Pure, headless crates (`protocol`, `classify`, `foreground`, `server`) hold all logic and are unit/integration tested with no UI. A tiny `hook` binary is what Claude Code's `PreToolUse` hook runs; it relays the request to a long-running daemon over a Windows named pipe and prints the daemon's allow/deny/ask decision back to Claude. The daemon is a Tauri tray app that implements the visible box and drives the headless `server`.

**Tech Stack:** Rust (edition 2021), Tauri v2 (2.11.x), WebView2, vanilla TypeScript + Vite, plain CSS with a custom-property theme contract, `serde`/`serde_json`/`toml`, the `windows` crate for Win32, `tokio` named pipes (daemon side), `std` file I/O on the pipe (hook side). Windows 11 only, x64. Testing: `cargo test` (Rust) + Vitest/happy-dom (TS).

## Global Constraints

- **Windows 11 only, x64.** All native code may assume Windows APIs.
- **Rust edition 2021** in every crate.
- **The tool never auto-decides.** No auto-approve path exists in v1. Suppression returns `Ask` (defer to Claude's normal terminal prompt), never `Allow`.
- **Fail safe.** Any error in the hook or a dead/missing daemon → the hook prints `Ask` and exits 0. Never silently `Allow`, never hard-block.
- **Named pipe path:** `\\.\pipe\mouse-alerts` (single source of truth: `protocol::PIPE_NAME`).
- **Wire format:** length-prefixed JSON — a little-endian `u32` byte length, then that many bytes of UTF-8 JSON.
- **Lightweight ethos** (carried from the user's other app): no heavy deps where a few lines of std suffice (e.g. substring matching over a regex engine for v1 classification).
- **Hook binary stays tiny:** `hook` depends only on `protocol` + `serde_json` + `std`. It must NOT depend on `tauri` or `tokio`.

---

## File Structure

```
Mouse Alerts/
├── Cargo.toml                       # [workspace] members + shared deps
├── crates/
│   ├── protocol/
│   │   ├── Cargo.toml
│   │   └── src/lib.rs               # Request, Response, Decision, framing, PIPE_NAME
│   ├── classify/
│   │   ├── Cargo.toml
│   │   └── src/lib.rs               # Config (+ defaults), Classification, classify()
│   ├── foreground/
│   │   ├── Cargo.toml
│   │   └── src/lib.rs               # pure decide_show()/matchers + thin Win32 reader
│   ├── server/
│   │   ├── Cargo.toml
│   │   └── src/lib.rs               # Presenter trait, handle_request(), run() pipe loop
│   └── hook/
│       ├── Cargo.toml
│       └── src/main.rs              # mouse-alerts-hook binary (stdin → pipe → stdout)
└── app/                             # the Tauri daemon ("mouse-alerts")
    ├── package.json
    ├── vite.config.ts
    ├── tsconfig.json
    ├── index.html
    ├── src/
    │   ├── main.ts                  # receive payload event, render, wire buttons
    │   ├── render.ts                # pure DOM builder for the box (testable)
    │   ├── render.test.ts
    │   └── theme.css                # --ma-* custom-property contract + default theme
    └── src-tauri/
        ├── Cargo.toml               # daemon crate (workspace member)
        ├── build.rs
        ├── tauri.conf.json
        └── src/
            ├── main.rs              # tray, hidden box window, spawn server::run
            └── presenter.rs         # TauriPresenter: impl server::Presenter
```

**Responsibility boundaries:**
- `protocol` — the only place that knows the wire types and pipe name. Shared by `hook`, `server`, daemon.
- `classify` — pure risk logic + config. No I/O beyond reading a config string.
- `foreground` — one pure function `decide_show()` (testable) + one thin Win32 reader (manual test).
- `server` — the daemon's brains, but UI-agnostic: it takes a `Presenter` so it can be tested with a fake box.
- `hook` — glue binary; almost all logic is two pure functions (`parse_hook_input`, `decision_to_output`).
- `app/src-tauri` — only the Tauri-specific shell + the real `Presenter`.

---

## MILESTONE A — Headless core (Tasks 1–5)

Produces a daemon `server` that round-trips real allow/deny/ask decisions over a real named pipe, fully `cargo test`-ed, with no window yet.

### Task 1: Workspace + `protocol` crate (wire types & framing)

**Files:**
- Create: `Cargo.toml` (workspace root)
- Create: `crates/protocol/Cargo.toml`
- Create: `crates/protocol/src/lib.rs`

**Interfaces:**
- Produces:
  - `protocol::PIPE_NAME: &str`
  - `protocol::RequestKind { Approval, Question }`
  - `protocol::Request { kind, project, project_dir, tool, summary, detail }` (all `String` except `kind`)
  - `protocol::Decision { Allow, Deny, Ask }` (Copy)
  - `protocol::Response { decision: Decision }`
  - `protocol::write_frame<W: Write, T: Serialize>(&mut W, &T) -> io::Result<()>`
  - `protocol::read_frame<R: Read, T: DeserializeOwned>(&mut R) -> io::Result<T>`

- [ ] **Step 1: Create the workspace root `Cargo.toml`**

```toml
[workspace]
resolver = "2"
members = ["crates/protocol", "crates/classify", "crates/foreground", "crates/server", "crates/hook"]
# app/src-tauri is added in Task 6.

[workspace.package]
edition = "2021"
version = "0.1.0"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

- [ ] **Step 2: Create `crates/protocol/Cargo.toml`**

```toml
[package]
name = "protocol"
edition.workspace = true
version.workspace = true

[dependencies]
serde = { workspace = true }
serde_json = { workspace = true }
```

- [ ] **Step 3: Write the failing test** in `crates/protocol/src/lib.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn request_round_trips_through_a_frame() {
        let req = Request {
            kind: RequestKind::Approval,
            project: "Mouse Alerts".into(),
            project_dir: r"C:\Users\sager\Git Repos\Mouse Alerts".into(),
            tool: "Bash".into(),
            summary: "Run the test suite".into(),
            detail: "npm test".into(),
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &req).unwrap();
        let mut cursor = Cursor::new(buf);
        let back: Request = read_frame(&mut cursor).unwrap();
        assert_eq!(req, back);
    }

    #[test]
    fn response_round_trips() {
        let resp = Response { decision: Decision::Deny };
        let mut buf = Vec::new();
        write_frame(&mut buf, &resp).unwrap();
        let back: Response = read_frame(&mut Cursor::new(buf)).unwrap();
        assert_eq!(resp, back);
    }
}
```

- [ ] **Step 4: Run the test to verify it fails**

Run: `cargo test -p protocol`
Expected: FAIL — `Request`, `write_frame`, etc. not found / does not compile.

- [ ] **Step 5: Write the implementation** at the top of `crates/protocol/src/lib.rs`

```rust
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const PIPE_NAME: &str = r"\\.\pipe\mouse-alerts";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    Approval,
    Question,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub kind: RequestKind,
    pub project: String,
    pub project_dir: String,
    pub tool: String,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Deny,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub decision: Decision,
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(msg).map_err(io::Error::other)?;
    let len = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> io::Result<T> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).map_err(io::Error::other)
}
```

- [ ] **Step 6: Run the test to verify it passes**

Run: `cargo test -p protocol`
Expected: PASS (2 passed).

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml crates/protocol
git commit -m "feat: workspace + protocol crate with framed wire types"
```

---

### Task 2: `classify` crate (risk classification + config)

**Files:**
- Create: `crates/classify/Cargo.toml`
- Create: `crates/classify/src/lib.rs`

**Interfaces:**
- Consumes: nothing from other crates.
- Produces:
  - `classify::Config` with `Default` (the 4 default pattern lists) and `Config::from_toml(&str) -> Result<Config, ...>`
  - `classify::Classification { dangerous: bool, reasons: Vec<String> }`
  - `classify::classify(tool: &str, detail: &str, project_dir: &str, cfg: &Config) -> Classification`

- [ ] **Step 1: Create `crates/classify/Cargo.toml`**

```toml
[package]
name = "classify"
edition.workspace = true
version.workspace = true

[dependencies]
serde = { workspace = true }
toml = "0.8"
```

- [ ] **Step 2: Write the failing tests** in `crates/classify/src/lib.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config { Config::default() }
    const PROJ: &str = r"C:\Users\sager\Git Repos\Mouse Alerts";

    #[test]
    fn plain_test_command_is_normal() {
        let c = classify("Bash", "npm test", PROJ, &cfg());
        assert!(!c.dangerous, "reasons: {:?}", c.reasons);
    }

    #[test]
    fn rm_rf_is_destructive() {
        let c = classify("Bash", "rm -rf build", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Destructive")));
    }

    #[test]
    fn force_push_is_git_danger() {
        let c = classify("Bash", "git push --force origin main", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Git")));
    }

    #[test]
    fn npm_install_is_system() {
        let c = classify("Bash", "npm install left-pad", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("System")));
    }

    #[test]
    fn env_file_is_secret() {
        let c = classify("Write", r"C:\Users\sager\Git Repos\Mouse Alerts\.env", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Secret")));
    }

    #[test]
    fn write_outside_project_is_dangerous() {
        let c = classify("Write", r"C:\Windows\System32\drivers\etc\hosts", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    #[test]
    fn write_inside_project_is_normal() {
        let c = classify("Write", r"C:\Users\sager\Git Repos\Mouse Alerts\src\main.rs", PROJ, &cfg());
        assert!(!c.dangerous, "reasons: {:?}", c.reasons);
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p classify`
Expected: FAIL — does not compile (`Config`, `classify` missing).

- [ ] **Step 4: Write the implementation** at the top of `crates/classify/src/lib.rs`

```rust
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub destructive_patterns: Vec<String>,
    pub git_patterns: Vec<String>,
    pub system_patterns: Vec<String>,
    pub secret_patterns: Vec<String>,
    /// File-targeting tools whose `detail` is a path we range-check against the project dir.
    pub path_tools: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            destructive_patterns: vec![
                "rm ", "rm -rf", "rmdir", "del ", "remove-item", "rd /s", "truncate",
            ].into_iter().map(String::from).collect(),
            git_patterns: vec![
                "push --force", "push -f", "reset --hard", "git clean",
                "branch -d", "branch -D", "push --delete", "tag -d",
            ].into_iter().map(String::from).collect(),
            system_patterns: vec![
                "npm install", "npm i ", "pip install", "cargo install", "winget install",
                "curl ", "invoke-webrequest", "iwr ", "sudo ", "reg add", "reg delete",
                "sc delete", "sc stop", "new-service",
            ].into_iter().map(String::from).collect(),
            secret_patterns: vec![
                ".env", ".credentials", "id_rsa", ".pem", ".key", "secrets",
            ].into_iter().map(String::from).collect(),
            path_tools: vec!["Write", "Edit", "NotebookEdit"].into_iter().map(String::from).collect(),
        }
    }
}

impl Config {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub dangerous: bool,
    pub reasons: Vec<String>,
}

fn any_match(haystack: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| haystack.contains(p.as_str()))
}

pub fn classify(tool: &str, detail: &str, project_dir: &str, cfg: &Config) -> Classification {
    let hay = detail.to_lowercase();
    let mut reasons = Vec::new();

    if any_match(&hay, &cfg.destructive_patterns) {
        reasons.push("Destructive file operation".to_string());
    }
    if any_match(&hay, &cfg.git_patterns) {
        reasons.push("Git/remote danger".to_string());
    }
    if any_match(&hay, &cfg.system_patterns) {
        reasons.push("System / install / network".to_string());
    }
    if any_match(&hay, &cfg.secret_patterns) {
        reasons.push("Secret/credential path".to_string());
    }

    // Outside-project write check for path-targeting tools.
    if cfg.path_tools.iter().any(|t| t.eq_ignore_ascii_case(tool)) {
        let target = detail.to_lowercase().replace('/', "\\");
        let proj = project_dir.to_lowercase().replace('/', "\\");
        let looks_absolute = detail.contains(":\\") || detail.starts_with("\\\\");
        if looks_absolute && !target.starts_with(&proj) {
            reasons.push("Outside-project path".to_string());
        }
    }

    Classification { dangerous: !reasons.is_empty(), reasons }
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p classify`
Expected: PASS (7 passed).

- [ ] **Step 6: Commit**

```bash
git add crates/classify
git commit -m "feat: risk classifier with default danger patterns"
```

---

### Task 3: `foreground` crate (suppression decision)

**Files:**
- Create: `crates/foreground/Cargo.toml`
- Create: `crates/foreground/src/lib.rs`

**Interfaces:**
- Produces:
  - `foreground::ForegroundInfo { process_name: String, title: String }`
  - `foreground::is_vscode(process_name: &str) -> bool`
  - `foreground::title_matches_project(title: &str, project: &str) -> bool`
  - `foreground::decide_show(fg: Option<&ForegroundInfo>, project: &str) -> bool` (true = show box)
  - `foreground::current_foreground() -> Option<ForegroundInfo>` (Win32; manual-tested, `#[cfg(windows)]`)

- [ ] **Step 1: Create `crates/foreground/Cargo.toml`**

```toml
[package]
name = "foreground"
edition.workspace = true
version.workspace = true

[target.'cfg(windows)'.dependencies.windows]
version = "0.58"
features = [
    "Win32_Foundation",
    "Win32_UI_WindowsAndMessaging",
    "Win32_System_Threading",
    "Win32_System_ProcessStatus",
]
```

- [ ] **Step 2: Write the failing tests** in `crates/foreground/src/lib.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn fg(proc: &str, title: &str) -> ForegroundInfo {
        ForegroundInfo { process_name: proc.into(), title: title.into() }
    }

    #[test]
    fn vscode_detected_case_insensitively() {
        assert!(is_vscode("Code.exe"));
        assert!(is_vscode("code.exe"));
        assert!(!is_vscode("chrome.exe"));
    }

    #[test]
    fn title_match_is_case_insensitive_substring() {
        assert!(title_matches_project("main.rs — Mouse Alerts — Visual Studio Code", "Mouse Alerts"));
        assert!(!title_matches_project("Other Repo — Visual Studio Code", "Mouse Alerts"));
    }

    #[test]
    fn suppress_only_when_same_project_vscode_is_foreground() {
        // Same project's VS Code in front → do NOT show.
        assert!(!decide_show(Some(&fg("Code.exe", "x — Mouse Alerts — Visual Studio Code")), "Mouse Alerts"));
        // A DIFFERENT project's VS Code in front → show (direct the user over).
        assert!(decide_show(Some(&fg("Code.exe", "y — Other Repo — Visual Studio Code")), "Mouse Alerts"));
        // A browser/video in front → show.
        assert!(decide_show(Some(&fg("chrome.exe", "YouTube")), "Mouse Alerts"));
        // Unknown foreground → show (safe direction).
        assert!(decide_show(None, "Mouse Alerts"));
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p foreground`
Expected: FAIL — does not compile.

- [ ] **Step 4: Write the pure implementation** at the top of `crates/foreground/src/lib.rs`

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundInfo {
    pub process_name: String,
    pub title: String,
}

pub fn is_vscode(process_name: &str) -> bool {
    process_name.eq_ignore_ascii_case("Code.exe")
}

pub fn title_matches_project(title: &str, project: &str) -> bool {
    title.to_lowercase().contains(&project.to_lowercase())
}

/// Returns true if the box should be SHOWN. Suppress (false) only when the
/// foreground window is the same project's VS Code window.
pub fn decide_show(fg: Option<&ForegroundInfo>, project: &str) -> bool {
    match fg {
        Some(info) if is_vscode(&info.process_name) && title_matches_project(&info.title, project) => false,
        _ => true,
    }
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p foreground`
Expected: PASS (3 passed).

- [ ] **Step 6: Add the Win32 reader** (not unit-tested — verified manually in Task 8). Append to `crates/foreground/src/lib.rs`:

```rust
#[cfg(windows)]
pub fn current_foreground() -> Option<ForegroundInfo> {
    use windows::Win32::Foundation::{CloseHandle, HWND, MAX_PATH};
    use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }

        let mut title_buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..n as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return Some(ForegroundInfo { process_name: String::new(), title });
        }

        let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut path_buf = [0u16; MAX_PATH as usize];
        let len = GetModuleFileNameExW(Some(handle), None, &mut path_buf);
        let _ = CloseHandle(handle);
        let full = String::from_utf16_lossy(&path_buf[..len as usize]);
        let process_name = full.rsplit(['\\', '/']).next().unwrap_or("").to_string();

        Some(ForegroundInfo { process_name, title })
    }
}
```

> Note for the implementer: confirm the exact `windows` v0.58 signatures with `cargo build -p foreground` and adjust call shapes if the crate version differs (the `HWND.0.is_null()` check and `Some(handle)` wrappers are version-sensitive). The *logic* is fixed; only the FFI call spelling may need a tweak.

- [ ] **Step 7: Verify it compiles**

Run: `cargo build -p foreground`
Expected: builds clean (warnings OK).

- [ ] **Step 8: Commit**

```bash
git add crates/foreground
git commit -m "feat: foreground suppression decision + Win32 reader"
```

---

### Task 4: `hook` binary (stdin → pipe → stdout, fail-safe)

**Files:**
- Create: `crates/hook/Cargo.toml`
- Create: `crates/hook/src/main.rs`

**Interfaces:**
- Consumes: `protocol::{Request, RequestKind, Response, Decision, PIPE_NAME, write_frame, read_frame}`
- Produces: the `mouse-alerts-hook` executable. Two pure, tested functions:
  - `parse_hook_input(v: &serde_json::Value) -> protocol::Request`
  - `decision_to_output(d: protocol::Decision) -> serde_json::Value`

- [ ] **Step 1: Create `crates/hook/Cargo.toml`**

```toml
[package]
name = "hook"
edition.workspace = true
version.workspace = true

[[bin]]
name = "mouse-alerts-hook"
path = "src/main.rs"

[dependencies]
protocol = { path = "../protocol" }
serde_json = { workspace = true }
```

- [ ] **Step 2: Write the failing tests** in `crates/hook/src/main.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Decision, RequestKind};
    use serde_json::json;

    #[test]
    fn parses_a_bash_tool_use() {
        let v = json!({
            "tool_name": "Bash",
            "cwd": r"C:\Users\sager\Git Repos\Mouse Alerts",
            "tool_input": { "command": "npm test", "description": "Run the test suite" }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Approval);
        assert_eq!(req.tool, "Bash");
        assert_eq!(req.project, "Mouse Alerts");
        assert_eq!(req.summary, "Run the test suite");
        assert_eq!(req.detail, "npm test");
    }

    #[test]
    fn parses_a_write_tool_use_using_file_path_as_detail() {
        let v = json!({
            "tool_name": "Write",
            "cwd": "/home/x/proj",
            "tool_input": { "file_path": "/home/x/proj/src/a.rs" }
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.detail, "/home/x/proj/src/a.rs");
        assert_eq!(req.project, "proj");
    }

    #[test]
    fn ask_question_tool_is_marked_as_question() {
        let v = json!({ "tool_name": "AskUserQuestion", "cwd": "/p", "tool_input": {} });
        let req = parse_hook_input(&v);
        assert_eq!(req.kind, RequestKind::Question);
    }

    #[test]
    fn allow_maps_to_permission_allow() {
        let out = decision_to_output(Decision::Allow);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "allow");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    }

    #[test]
    fn deny_maps_to_permission_deny_with_reason() {
        let out = decision_to_output(Decision::Deny);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(out["hookSpecificOutput"]["permissionDecisionReason"].is_string());
    }

    #[test]
    fn ask_maps_to_permission_ask() {
        let out = decision_to_output(Decision::Ask);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "ask");
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p hook`
Expected: FAIL — does not compile.

- [ ] **Step 4: Write the implementation** at the top of `crates/hook/src/main.rs`

```rust
use protocol::{read_frame, write_frame, Decision, Request, RequestKind, Response, PIPE_NAME};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{Read, Write};

fn basename(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_string()
}

fn parse_hook_input(v: &Value) -> Request {
    let tool = v["tool_name"].as_str().unwrap_or("").to_string();
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let input = &v["tool_input"];

    // detail: prefer command, then file_path/path/url, else compact JSON of the input.
    let detail = input["command"].as_str()
        .or_else(|| input["file_path"].as_str())
        .or_else(|| input["path"].as_str())
        .or_else(|| input["url"].as_str())
        .map(String::from)
        .unwrap_or_else(|| input.to_string());

    let summary = input["description"].as_str().unwrap_or("").to_string();

    let kind = if tool == "AskUserQuestion" {
        RequestKind::Question
    } else {
        RequestKind::Approval
    };

    Request { kind, project: basename(&cwd), project_dir: cwd, tool, summary, detail }
}

fn decision_to_output(d: Decision) -> Value {
    let (decision, reason) = match d {
        Decision::Allow => ("allow", ""),
        Decision::Deny => ("deny", "Denied from the Mouse Alerts box"),
        Decision::Ask => ("ask", ""),
    };
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": decision,
            "permissionDecisionReason": reason
        }
    })
}

/// Talk to the daemon. Any failure returns Ask (fail-safe).
fn ask_daemon(req: &Request) -> Decision {
    let mut pipe = match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
        Ok(p) => p,
        Err(_) => return Decision::Ask,
    };
    if write_frame(&mut pipe, req).is_err() {
        return Decision::Ask;
    }
    match read_frame::<_, Response>(&mut pipe) {
        Ok(resp) => resp.decision,
        Err(_) => Decision::Ask,
    }
}

fn main() {
    let mut raw = String::new();
    let decision = if std::io::stdin().read_to_string(&mut raw).is_ok() {
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => ask_daemon(&parse_hook_input(&v)),
            Err(_) => Decision::Ask,
        }
    } else {
        Decision::Ask
    };
    let out = decision_to_output(decision);
    let _ = writeln!(std::io::stdout(), "{out}");
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p hook`
Expected: PASS (6 passed).

- [ ] **Step 6: Commit**

```bash
git add crates/hook
git commit -m "feat: mouse-alerts-hook client, fail-safe to Ask"
```

---

### Task 5: `server` crate (pipe loop + request handling, fake-box tested)

**Files:**
- Create: `crates/server/Cargo.toml`
- Create: `crates/server/src/lib.rs`

**Interfaces:**
- Consumes: `protocol::*`, `classify::{Config, Classification, classify}`, `foreground::{ForegroundInfo, decide_show}`
- Produces:
  - `server::Presenter` trait: `fn present(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>>`
  - `server::handle_request(req: Request, cfg: &Config, fg: Option<ForegroundInfo>, presenter: &dyn Presenter) -> Decision` (async)
  - `server::run<P: Presenter>(cfg: Config, presenter: Arc<P>) -> !` (async pipe accept-loop; used by the daemon in Task 8)

- [ ] **Step 1: Create `crates/server/Cargo.toml`**

```toml
[package]
name = "server"
edition.workspace = true
version.workspace = true

[dependencies]
protocol = { path = "../protocol" }
classify = { path = "../classify" }
foreground = { path = "../foreground" }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros", "net", "io-util"] }

[dev-dependencies]
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros", "net", "io-util", "time"] }
```

- [ ] **Step 2: Write the failing tests** in `crates/server/src/lib.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use classify::Config;
    use foreground::ForegroundInfo;
    use protocol::{Decision, Request, RequestKind};
    use std::future::Future;
    use std::pin::Pin;

    fn req(detail: &str) -> Request {
        Request {
            kind: RequestKind::Approval,
            project: "Mouse Alerts".into(),
            project_dir: r"C:\proj".into(),
            tool: "Bash".into(),
            summary: "s".into(),
            detail: detail.into(),
        }
    }

    struct FakePresenter { returns: Decision, saw_dangerous: std::sync::Mutex<Option<bool>> }
    impl Presenter for FakePresenter {
        fn present(&self, _req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>> {
            *self.saw_dangerous.lock().unwrap() = Some(class.dangerous);
            let d = self.returns;
            Box::pin(async move { d })
        }
    }

    #[tokio::test]
    async fn suppressed_when_same_project_vscode_focused() {
        let fp = FakePresenter { returns: Decision::Allow, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo {
            process_name: "Code.exe".into(),
            title: "x — Mouse Alerts — Visual Studio Code".into(),
        });
        let d = handle_request(req("npm test"), &Config::default(), fg, &fp).await;
        assert_eq!(d, Decision::Ask); // suppressed → Ask, presenter never consulted
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), None);
    }

    #[tokio::test]
    async fn presents_and_returns_user_decision_when_not_suppressed() {
        let fp = FakePresenter { returns: Decision::Deny, saw_dangerous: Default::default() };
        let fg = Some(ForegroundInfo { process_name: "chrome.exe".into(), title: "YouTube".into() });
        let d = handle_request(req("rm -rf build"), &Config::default(), fg, &fp).await;
        assert_eq!(d, Decision::Deny);
        assert_eq!(*fp.saw_dangerous.lock().unwrap(), Some(true)); // danger flowed to the box
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p server`
Expected: FAIL — does not compile.

- [ ] **Step 4: Write the implementation** at the top of `crates/server/src/lib.rs`

```rust
use classify::{classify, Classification, Config};
use foreground::{decide_show, ForegroundInfo};
use protocol::{read_frame, write_frame, Decision, Request, Response};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub trait Presenter: Send + Sync + 'static {
    fn present(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>>;
}

pub async fn handle_request(
    req: Request,
    cfg: &Config,
    fg: Option<ForegroundInfo>,
    presenter: &dyn Presenter,
) -> Decision {
    if !decide_show(fg.as_ref(), &req.project) {
        return Decision::Ask; // suppressed: defer to Claude's normal prompt
    }
    let class = classify(&req.tool, &req.detail, &req.project_dir, cfg);
    presenter.present(req, class).await
}

/// Accept-loop over the named pipe. One request/response per connection.
pub async fn run<P: Presenter>(cfg: Config, presenter: Arc<P>) -> ! {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ServerOptions;

    loop {
        let server = ServerOptions::new()
            .first_pipe_instance(false)
            .create(protocol::PIPE_NAME)
            .expect("create pipe instance");

        if server.connect().await.is_err() {
            continue;
        }

        let cfg = cfg.clone();
        let presenter = presenter.clone();
        tokio::spawn(async move {
            let mut server = server;
            // Read one length-prefixed frame.
            let mut len_buf = [0u8; 4];
            if server.read_exact(&mut len_buf).await.is_err() { return; }
            let len = u32::from_le_bytes(len_buf) as usize;
            let mut buf = vec![0u8; len];
            if server.read_exact(&mut buf).await.is_err() { return; }
            let req: Request = match serde_json::from_slice(&buf) {
                Ok(r) => r,
                Err(_) => return,
            };

            let fg = foreground::current_foreground();
            let decision = handle_request(req, &cfg, fg, presenter.as_ref()).await;

            // Write the response frame.
            let resp = Response { decision };
            let mut out = Vec::new();
            if write_frame(&mut out, &resp).is_ok() {
                let _ = server.write_all(&out).await;
                let _ = server.flush().await;
            }
        });
    }
}
```

> Note: `run()` adds a `serde_json` use. Add `serde_json = { workspace = true }` to `crates/server/Cargo.toml` `[dependencies]`. The `read_frame`/`write_frame` imports are used in tests/other paths; keep `read_frame` import only if used, else drop to avoid a warning.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p server`
Expected: PASS (2 passed).

- [ ] **Step 6: Commit**

```bash
git add crates/server
git commit -m "feat: server request handling + named-pipe accept loop"
```

---

## MILESTONE B — Tauri app, box UI, and live wiring (Tasks 6–9)

### Task 6: Scaffold the Tauri app + prove the box draws over fullscreen video

This is the **core de-risking milestone**: a frameless, always-on-top, rounded window that appears at the cursor over a fullscreen YouTube video — driven by a tray "Test box" menu item. No pipe wiring yet.

**Files:**
- Create (via CLI then edit): `app/` Tauri project, `app/src-tauri/tauri.conf.json`, `app/src-tauri/src/main.rs`
- Modify: root `Cargo.toml` (add `app/src-tauri` to workspace members)

**Interfaces:**
- Produces: a runnable `mouse-alerts` daemon exe with a tray icon and a working hidden box window shown at the cursor.

- [ ] **Step 1: Scaffold the Tauri app into `app/`**

Run (PowerShell, from repo root):
```
npm create tauri-app@latest app -- --template vanilla-ts --manager npm --identifier com.sager.mousealerts
```
Accept defaults. This creates `app/` with `app/src-tauri` (Tauri v2) and a Vite + vanilla-TS frontend.

- [ ] **Step 2: Add the app to the workspace**

Edit root `Cargo.toml` members to:
```toml
members = ["crates/protocol", "crates/classify", "crates/foreground", "crates/server", "crates/hook", "app/src-tauri"]
```
If `app/src-tauri/Cargo.toml` contains its own `[workspace]` table, delete that table (it must be a member, not a nested workspace). Ensure its `[package] edition = "2021"`.

- [ ] **Step 3: Configure the box window** in `app/src-tauri/tauri.conf.json`

Set the app's single window in `app.windows` to:
```json
{
  "label": "box",
  "width": 340,
  "height": 150,
  "decorations": false,
  "transparent": true,
  "alwaysOnTop": true,
  "skipTaskbar": true,
  "resizable": false,
  "visible": false,
  "focus": false
}
```
Also set `"app": { "withGlobalTauri": true }` so the frontend can call `window`-scoped APIs, and confirm `build.frontendDist`/`devUrl` point at the Vite output (left as scaffolded).

- [ ] **Step 4: Tray + show-at-cursor in `app/src-tauri/src/main.rs`**

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, PhysicalPosition};

fn show_box_at_cursor(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("box") {
        if let Ok(pos) = app.cursor_position() {
            // Offset so the Approve button isn't directly under the pointer.
            let _ = win.set_position(PhysicalPosition::new(pos.x + 12.0, pos.y + 12.0));
        }
        let _ = win.show();
        let _ = win.set_always_on_top(true);
    }
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let test_item = MenuItem::with_id(app, "test", "Test box", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&test_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "test" => show_box_at_cursor(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            // Hide the box on launch (config starts it hidden, but ensure it).
            if let Some(win) = app.get_webview_window("box") {
                let _ = win.hide();
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

> Confirm exact Tauri v2 API names against the installed 2.11.x (`cursor_position`, `set_always_on_top`, `get_webview_window`, tray/menu builders). If a name differs, the intent per call is fixed; adjust the spelling.

- [ ] **Step 5: Put a visible placeholder in the frontend**

Replace `app/src/main.ts` body and `app/index.html` `<body>` with a simple centered box (e.g. a `<div class="box">Mouse Alerts test</div>`) and a transparent page background so the rounded window reads as a floating card.

- [ ] **Step 6: Run and verify over fullscreen video (MANUAL)**

Run: `cd app && npm install && npm run tauri dev`
Then: open a YouTube video, make it fullscreen, click the tray **Test box**.
Expected: the box appears at the mouse cursor, on top of the fullscreen video, with no taskbar entry and no window chrome.

- [ ] **Step 7: Commit**

```bash
git add app Cargo.toml
git commit -m "feat: Tauri tray app with frameless on-top box shown at cursor"
```

---

### Task 7: Box UI — themed rendering of compact / danger / Q&A states

**Files:**
- Create: `app/src/render.ts`
- Create: `app/src/render.test.ts`
- Create: `app/src/theme.css`
- Modify: `app/src/main.ts`, `app/index.html`
- Modify: `app/package.json` (add Vitest + happy-dom)

**Interfaces:**
- Produces:
  - `Payload` type: `{ kind: "approval" | "question", project, tool, summary, detail, dangerous: boolean, reasons: string[] }`
  - `renderBox(payload: Payload, onDecision: (d: "allow"|"deny"|"ask") => void): HTMLElement`

- [ ] **Step 1: Add test deps** to `app/package.json` `devDependencies` and a `"test": "vitest run"` script:
```json
"vitest": "^2", "happy-dom": "^15"
```
Create `app/vitest.config.ts`:
```ts
import { defineConfig } from "vitest/config";
export default defineConfig({ test: { environment: "happy-dom" } });
```

- [ ] **Step 2: Write the failing tests** in `app/src/render.test.ts`

```ts
import { describe, it, expect, vi } from "vitest";
import { renderBox, type Payload } from "./render";

const base: Payload = {
  kind: "approval", project: "Mouse Alerts", tool: "Bash",
  summary: "Run the test suite", detail: "npm test", dangerous: false, reasons: [],
};

describe("renderBox", () => {
  it("shows project, summary and Approve/Deny for a normal approval", () => {
    const el = renderBox(base, () => {});
    expect(el.querySelector(".ma-project")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".ma-summary")?.textContent).toContain("Run the test suite");
    expect(el.querySelector('[data-action="allow"]')).toBeTruthy();
    expect(el.querySelector('[data-action="deny"]')).toBeTruthy();
    expect(el.classList.contains("ma-danger")).toBe(false);
  });

  it("adds danger class, shows detail, and disables Approve briefly when dangerous", () => {
    const el = renderBox({ ...base, detail: "rm -rf build", dangerous: true, reasons: ["Destructive file operation"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("rm -rf build");
    const approve = el.querySelector('[data-action="allow"]') as HTMLButtonElement;
    expect(approve.disabled).toBe(true); // re-enabled by a timer in the real app
  });

  it("renders a question as an OK-only nudge", () => {
    const el = renderBox({ ...base, kind: "question" }, () => {});
    expect(el.querySelector('[data-action="allow"]')?.textContent).toContain("OK");
    expect(el.querySelector('[data-action="deny"]')).toBeNull();
  });

  it("calls onDecision with the clicked action", () => {
    const spy = vi.fn();
    const el = renderBox(base, spy);
    (el.querySelector('[data-action="deny"]') as HTMLButtonElement).click();
    expect(spy).toHaveBeenCalledWith("deny");
  });
});
```

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cd app && npm install && npm test`
Expected: FAIL — `./render` not found.

- [ ] **Step 4: Write `app/src/render.ts`**

```ts
export type Payload = {
  kind: "approval" | "question";
  project: string;
  tool: string;
  summary: string;
  detail: string;
  dangerous: boolean;
  reasons: string[];
};

export function renderBox(p: Payload, onDecision: (d: "allow" | "deny" | "ask") => void): HTMLElement {
  const box = document.createElement("div");
  box.className = "ma-box" + (p.dangerous ? " ma-danger" : "");

  const project = document.createElement("div");
  project.className = "ma-project";
  project.textContent = p.project;
  box.appendChild(project);

  if (p.kind === "question") {
    const msg = document.createElement("div");
    msg.className = "ma-summary";
    msg.textContent = "Claude has a question for you";
    box.appendChild(msg);

    const ok = button("allow", "OK");
    ok.addEventListener("click", () => onDecision("allow"));
    box.appendChild(actions([ok]));
    return box;
  }

  const summary = document.createElement("div");
  summary.className = "ma-summary";
  summary.textContent = `${p.tool}: ${p.summary || p.detail}`;
  box.appendChild(summary);

  if (p.dangerous) {
    const detail = document.createElement("pre");
    detail.className = "ma-detail";
    detail.textContent = p.detail;
    box.appendChild(detail);

    const why = document.createElement("div");
    why.className = "ma-reasons";
    why.textContent = p.reasons.join(", ");
    box.appendChild(why);
  }

  const approve = button("allow", "Approve");
  const deny = button("deny", "Deny");
  if (p.dangerous) {
    approve.disabled = true;
    setTimeout(() => { approve.disabled = false; }, 1000);
  }
  approve.addEventListener("click", () => onDecision("allow"));
  deny.addEventListener("click", () => onDecision("deny"));
  box.appendChild(actions([approve, deny]));
  return box;
}

function button(action: string, label: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.dataset.action = action;
  b.textContent = label;
  b.className = "ma-btn ma-btn-" + action;
  return b;
}

function actions(children: HTMLElement[]): HTMLElement {
  const row = document.createElement("div");
  row.className = "ma-actions";
  children.forEach((c) => row.appendChild(c));
  return row;
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd app && npm test`
Expected: PASS (4 passed).

- [ ] **Step 6: Write the theme contract** `app/src/theme.css` (no hardcoded colors in markup)

```css
:root {
  --ma-bg: #1e1e2e; --ma-fg: #e6e6f0; --ma-accent: #89b4fa;
  --ma-danger: #f38ba8; --ma-radius: 12px; --ma-font: "Segoe UI", system-ui, sans-serif;
  --ma-approve-bg: var(--ma-accent); --ma-deny-bg: #45475a;
}
html, body { margin: 0; background: transparent; font-family: var(--ma-font); }
.ma-box {
  background: var(--ma-bg); color: var(--ma-fg); border-radius: var(--ma-radius);
  padding: 12px 14px; box-shadow: 0 6px 24px rgba(0,0,0,.45); user-select: none;
}
.ma-box.ma-danger { outline: 2px solid var(--ma-danger); }
.ma-project { font-size: 11px; opacity: .7; margin-bottom: 4px; }
.ma-summary { font-size: 14px; margin-bottom: 8px; }
.ma-detail { font-size: 12px; background: rgba(0,0,0,.3); padding: 6px; border-radius: 6px; white-space: pre-wrap; }
.ma-reasons { color: var(--ma-danger); font-size: 11px; margin: 6px 0; }
.ma-actions { display: flex; gap: 8px; margin-top: 8px; }
.ma-btn { flex: 1; border: 0; border-radius: 8px; padding: 8px; color: var(--ma-fg); font-size: 13px; cursor: pointer; }
.ma-btn-allow { background: var(--ma-approve-bg); color: #11111b; }
.ma-btn-deny { background: var(--ma-deny-bg); }
.ma-btn:disabled { opacity: .4; cursor: default; }
```

- [ ] **Step 7: Wire `app/src/main.ts`** to render from a Tauri event and import the CSS (event payload wiring is completed/tested live in Task 8):

```ts
import "./theme.css";
import { renderBox, type Payload } from "./render";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";

const root = document.getElementById("app")!;

listen<Payload>("ma://show", (e) => {
  root.replaceChildren(renderBox(e.payload, (d) => invoke("submit_decision", { decision: d })));
});
```
Ensure `app/index.html` has `<div id="app"></div>` and loads `src/main.ts`.

- [ ] **Step 8: Commit**

```bash
git add app
git commit -m "feat: themed box rendering for approval/danger/question states"
```

---

### Task 8: Wire the daemon — pipe server + real presenter, end-to-end

**Files:**
- Create: `app/src-tauri/src/presenter.rs`
- Modify: `app/src-tauri/src/main.rs`
- Modify: `app/src-tauri/Cargo.toml` (depend on workspace crates + tokio + serde_json)

**Interfaces:**
- Consumes: `server::{Presenter, run}`, `protocol::*`, `classify::Config`
- Produces: `TauriPresenter` (impl `server::Presenter`) and a `submit_decision` Tauri command. The running daemon now answers the `hook` over the pipe.

- [ ] **Step 1: Add deps** to `app/src-tauri/Cargo.toml`:
```toml
protocol = { path = "../../crates/protocol" }
classify = { path = "../../crates/classify" }
server   = { path = "../../crates/server" }
serde_json = { workspace = true }
tokio = { version = "1", features = ["rt-multi-thread", "sync"] }
```

- [ ] **Step 2: Write `app/src-tauri/src/presenter.rs`**

```rust
use classify::Classification;
use protocol::{Decision, Request, RequestKind};
use serde_json::json;
use server::Presenter;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};
use tokio::sync::oneshot;

/// Holds the channel that the frontend's `submit_decision` will fire.
#[derive(Default)]
pub struct Pending(pub Mutex<Option<oneshot::Sender<Decision>>>);

pub struct TauriPresenter {
    pub app: AppHandle,
}

impl Presenter for TauriPresenter {
    fn present(&self, req: Request, class: Classification) -> Pin<Box<dyn Future<Output = Decision> + Send>> {
        let app = self.app.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            *app.state::<Pending>().0.lock().unwrap() = Some(tx);

            let kind = match req.kind { RequestKind::Question => "question", _ => "approval" };
            let payload = json!({
                "kind": kind, "project": req.project, "tool": req.tool,
                "summary": req.summary, "detail": req.detail,
                "dangerous": class.dangerous, "reasons": class.reasons,
            });

            // Show at cursor and emit the payload — on the main thread.
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app2.get_webview_window("box") {
                    if let Ok(pos) = app2.cursor_position() {
                        let _ = win.set_position(PhysicalPosition::new(pos.x + 12.0, pos.y + 12.0));
                    }
                    let _ = win.emit("ma://show", payload);
                    let _ = win.show();
                    let _ = win.set_always_on_top(true);
                }
            });

            let decision = rx.await.unwrap_or(Decision::Ask);
            let app3 = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app3.get_webview_window("box") { let _ = win.hide(); }
            });
            decision
        })
    }
}

#[tauri::command]
pub fn submit_decision(app: AppHandle, decision: String) {
    let d = match decision.as_str() {
        "allow" => Decision::Allow,
        "deny" => Decision::Deny,
        _ => Decision::Ask,
    };
    if let Some(tx) = app.state::<Pending>().0.lock().unwrap().take() {
        let _ = tx.send(d);
    }
}
```

> Confirm `Emitter`/`run_on_main_thread`/`cursor_position` names against installed Tauri 2.11.x. The shape (oneshot from present → command fills it) is the fixed design.

- [ ] **Step 3: Spawn the server in `main.rs`**

Add to imports and the `setup` closure:
```rust
mod presenter;
use presenter::{submit_decision, Pending, TauriPresenter};
use std::sync::Arc;
```
In `tauri::Builder::default()` add `.manage(Pending::default())` and `.invoke_handler(tauri::generate_handler![submit_decision])`. Inside `setup`, after building the tray:
```rust
let handle = app.handle().clone();
let cfg = classify::Config::default(); // disk-loaded config comes in Task 9
let presenter = Arc::new(TauriPresenter { app: handle.clone() });
tauri::async_runtime::spawn(async move {
    server::run(cfg, presenter).await;
});
```

- [ ] **Step 4: Build the hook and daemon**

Run: `cargo build --release -p hook` and `cd app && npm run tauri build` (or `npm run tauri dev` for testing).
Expected: both compile.

- [ ] **Step 5: End-to-end manual test WITHOUT Claude** (isolate the pipe path)

Start the daemon (`npm run tauri dev`). Then in a separate PowerShell, pipe a fake hook payload into the hook binary:
```
'{ "tool_name":"Bash","cwd":"C:/x/Mouse Alerts","tool_input":{"command":"rm -rf build","description":"clean"} }' | ./target/release/mouse-alerts-hook.exe
```
Expected: a **red** box appears at the cursor; clicking **Deny** makes the command print
`{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny",...}}`.
Test the suppression path too: focus this repo's VS Code window, re-run — expect no box and a `permissionDecision":"ask"` output.

- [ ] **Step 6: Commit**

```bash
git add app
git commit -m "feat: wire daemon pipe server to the real Tauri box presenter"
```

---

### Task 9: Config file + Claude Code hook registration + run-at-login

**Files:**
- Create: `docs/INSTALL.md`
- Modify: `app/src-tauri/src/main.rs` (load config from disk; autostart)
- Modify: `app/src-tauri/Cargo.toml` (add `tauri-plugin-autostart`, `dirs`)

**Interfaces:**
- Consumes: `classify::Config::from_toml`
- Produces: a documented, installable tool that registers itself with Claude Code.

- [ ] **Step 1: Load config from disk** — replace `Config::default()` in `main.rs` setup with a loader:

```rust
fn load_config() -> classify::Config {
    let path = dirs::config_dir()
        .map(|d| d.join("mouse-alerts").join("config.toml"));
    if let Some(p) = path {
        if let Ok(s) = std::fs::read_to_string(&p) {
            if let Ok(c) = classify::Config::from_toml(&s) { return c; }
        }
    }
    classify::Config::default()
}
```
Add `dirs = "5"` to `app/src-tauri/Cargo.toml`. Use `load_config()` where Task 8 used `Config::default()`.

- [ ] **Step 2: Add autostart** — add `tauri-plugin-autostart` and in `setup` enable it so the daemon launches at login (per the plugin's README for v2). Confirm the exact builder call against the installed plugin version.

- [ ] **Step 3: Write `docs/INSTALL.md`** with the Claude Code hook registration. The user adds to `C:\Users\sager\.claude\settings.json`:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion",
        "hooks": [
          { "type": "command", "command": "C:\\Users\\sager\\Git Repos\\Mouse Alerts\\target\\release\\mouse-alerts-hook.exe" }
        ]
      }
    ]
  }
}
```
Document: build with `cargo build --release -p hook` and `npm run tauri build`; the daemon installs/runs from the tray; config lives at `%APPDATA%\mouse-alerts\config.toml` (document the four pattern lists with the defaults from Task 2).

- [ ] **Step 4: Full live test with Claude Code**

In a Claude Code terminal session in another repo, ask Claude to run a harmless command (e.g. `git status`) and a dangerous one (e.g. create then `rm -rf` a temp dir). With focus on a YouTube video:
Expected: a calm box for `git status`, a red/expanded box for the `rm -rf`, both clickable, decisions honored by Claude. With this repo's VS Code focused: no box, normal terminal prompt.

- [ ] **Step 5: Commit**

```bash
git add app docs/INSTALL.md
git commit -m "feat: disk config, autostart, and Claude Code hook install docs"
```

---

## Deferred to v2 (captured, not built here)

See the spec's "out of scope" section. Notably **Peacock color matching** slots in with
near-zero structural change: in Task 8's `present()`, after computing the payload, read
`<project_dir>/.vscode/settings.json` → `peacock.color`, and pass it through as an extra
`accent` field; the frontend sets `el.style.setProperty("--ma-accent", accent)` before
rendering. An optional attention-pulse is a CSS keyframe animation on `.ma-box` using that
color. The theme contract (Task 7) was designed so this is a per-request variable override,
not a code change. (Do NOT reimplement Peacock's window coloring or attempt to pulse VS
Code's own window — see spec.)

## Self-Review (completed by plan author)

**Spec coverage:**
- At-cursor box over fullscreen video → Task 6 (proven) + Task 8.
- Tray daemon + warm window → Task 6/8. Hook client → Task 4. Pipe IPC → Task 1/5/8.
- "Tool never auto-decides" / suppression returns Ask → Task 3 + Task 5 tests.
- Every-approval scope (Bash/Write/Edit/NotebookEdit/WebFetch) → Task 9 matcher.
- One-line summary → `summary` field, Task 4/7. Adaptive compact vs red/expanded → Task 7.
- Danger categories (4) → Task 2. Deny blocks one call → Task 4 `decision_to_output`.
- Q&A OK-nudge → Task 4 (kind) + Task 7 (render) + matcher includes AskUserQuestion.
- Per-window suppression + title heuristic + limitation → Task 3.
- Theme contract / no hardcoded colors / semantic danger state → Task 7.
- Fail-safe (dead daemon/malformed → Ask) → Task 4 (`ask_daemon`, `main`).
- Project header on box → Task 4 (`project`) + Task 7.
- v2 parked (transcript detail, click-to-answer, deny-reason, extra themes) → not implemented; box leaves room.

**Placeholder scan:** No TBD/TODO steps; every code step shows complete code. Three honest "confirm the exact installed-version API spelling" notes (Win32 `windows` crate, Tauri v2 window/tray/emit, autostart plugin) — these are version-verification notes, not missing logic; the intended call and the surrounding design are fully specified.

**Type consistency:** `Request`/`Response`/`Decision`/`RequestKind` defined in Task 1 and used identically in Tasks 4, 5, 8. `Classification { dangerous, reasons }` from Task 2 used in Tasks 5, 8. `Payload` fields in Task 7 match the JSON emitted in Task 8. `decide_show` (Task 3) consumed in Task 5. `Presenter::present` signature identical in Tasks 5 and 8. `submit_decision` command (Task 8) matches the frontend `invoke("submit_decision", { decision })` (Task 7).
