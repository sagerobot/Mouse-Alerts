# Project Name From Git Root Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Resolve the alert's project name and `project_dir` from the nearest ancestor containing a `.git` entry, so a session running in a subdirectory (e.g. `…/Mouse Alerts/app`) shows "Mouse Alerts", not "app".

**Architecture:** Add two functions to `crates/hook/src/main.rs` — a pure `resolve_project_with(cwd, has_git)` that walks `Path::ancestors()` and returns `(name, dir)` from the first ancestor with a `.git` (falling back to today's `(basename(cwd), cwd)`), and a thin real wrapper `resolve_project(cwd)` using `|p| p.join(".git").exists()`. Swap the two `Request`-construction sites to call it. No other crate, the daemon, the protocol, or the frontend changes.

**Tech Stack:** Rust (std only — `std::path::Path`), the `hook` crate (a normal non-Tauri binary).

## Global Constraints

- **Only modify `crates/hook/src/main.rs`.** No other file, crate, protocol, daemon, or frontend change.
- **No new dependencies** — `std::path` only.
- **Graceful fallback:** when no `.git` is found up the tree (or `cwd` is empty / a filesystem error occurs), return `(basename(cwd), cwd)` — identical to today. Never panic (`.exists()` swallows I/O errors).
- **Root marker:** the nearest ancestor containing a `.git` **entry** — file *or* directory (`.exists()` matches both, so git worktrees/submodules resolve).
- **`ancestors()` yields `cwd` first**, so an in-place repo root matches at `cwd` before any ancestor is examined.
- **Commit convention (CLAUDE.md):** *Branch for changes; commit/push only when asked.* Before the task, create branch `feat/project-name-from-git-root`. Commit locally; do **not** push.
- **Tests:** `cargo test -p hook` (the hook is a plain cargo crate — no Tauri CLI needed).
- **Windows:** paths use `\` (and sometimes `/`); rely on `std::path`, which treats both as separators and handles drive roots.

---

### Task 1: Git-root project resolution in the hook

Add the pure resolver + real wrapper, unit-test the resolver via an injected predicate, then route both `Request` sites through it. Existing hook tests must stay green.

**Files:**
- Modify: `crates/hook/src/main.rs` (add two functions after `basename`; swap the `basename(&cwd)`/`project_dir: cwd` in `parse_hook_input` ~line 44 and `stop_notification` ~line 161; add tests in the `#[cfg(test)] mod tests` block).

**Interfaces:**
- Consumes: existing `fn basename(path: &str) -> String` (splits on both `\` and `/`).
- Produces:
  - `fn resolve_project_with(cwd: &str, has_git: impl Fn(&std::path::Path) -> bool) -> (String, String)` — `(project_name, project_dir)`.
  - `fn resolve_project(cwd: &str) -> (String, String)` — real wrapper (`.git` existence check).

- [ ] **Step 1: Write the failing tests**

Add these tests inside the existing `#[cfg(test)] mod tests { … }` block in `crates/hook/src/main.rs` (it already has `use super::*;`):

```rust
#[test]
fn resolve_project_uses_dot_git_at_cwd() {
    // Predicate true for the first ancestor (cwd itself) → returns cwd's basename + path.
    let (name, dir) = resolve_project_with(r"C:\proj\Mouse Alerts", |_| true);
    assert_eq!(name, "Mouse Alerts");
    assert_eq!(dir, r"C:\proj\Mouse Alerts");
}

#[test]
fn resolve_project_walks_up_to_the_git_root() {
    let root = r"C:\Users\me\Mouse Alerts";
    let (name, dir) = resolve_project_with(
        r"C:\Users\me\Mouse Alerts\app\src",
        |p| p == std::path::Path::new(root),
    );
    assert_eq!(name, "Mouse Alerts");
    assert_eq!(dir, root);
}

#[test]
fn resolve_project_falls_back_to_cwd_when_no_git() {
    let (name, dir) = resolve_project_with(r"C:\Users\me\Mouse Alerts\app", |_| false);
    assert_eq!(name, "app");
    assert_eq!(dir, r"C:\Users\me\Mouse Alerts\app");
}

#[test]
fn resolve_project_handles_empty_cwd() {
    // The only ancestor is the empty path (skipped) → fallback to ("", "").
    let (name, dir) = resolve_project_with("", |_| true);
    assert_eq!(name, "");
    assert_eq!(dir, "");
}

#[test]
fn resolve_project_handles_unix_separators() {
    let (name, dir) = resolve_project_with(
        "/home/me/proj/sub",
        |p| p == std::path::Path::new("/home/me/proj"),
    );
    assert_eq!(name, "proj");
    assert_eq!(dir, "/home/me/proj");
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p hook`
Expected: FAIL — compile error `cannot find function 'resolve_project_with' in this scope`.

- [ ] **Step 3: Add the resolver + wrapper**

In `crates/hook/src/main.rs`, immediately after the `basename` function, add:

```rust
/// Walk up from `cwd`; the project root is the nearest ancestor for which
/// `has_git` is true. Returns `(project_name, project_dir)` — the root's
/// basename and full path. Falls back to `(basename(cwd), cwd)` when no
/// ancestor qualifies. Pure: the filesystem check is injected as `has_git`.
fn resolve_project_with(cwd: &str, has_git: impl Fn(&std::path::Path) -> bool) -> (String, String) {
    for anc in std::path::Path::new(cwd).ancestors() {
        if anc.as_os_str().is_empty() {
            continue;
        }
        if has_git(anc) {
            let dir = anc.to_string_lossy().into_owned();
            return (basename(&dir), dir);
        }
    }
    (basename(cwd), cwd.to_string())
}

/// Real wrapper: an ancestor qualifies iff it contains a `.git` entry
/// (file or directory — a file covers git worktrees/submodules).
fn resolve_project(cwd: &str) -> (String, String) {
    resolve_project_with(cwd, |p| p.join(".git").exists())
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p hook`
Expected: PASS — the five new `resolve_project_*` tests pass, and all pre-existing hook tests still pass (their `cwd` is either the real repo root, which matches `.git` at `cwd`, or a fictional absolute path with no `.git`, which falls back to the same `basename(cwd)` as before).

- [ ] **Step 5: Route `parse_hook_input` through the resolver**

In `parse_hook_input`, replace the final `Request { … }` line (currently `main.rs:44`, `project: basename(&cwd), project_dir: cwd`) with:

```rust
    let (project, project_dir) = resolve_project(&cwd);
    Request { kind, project, project_dir, tool, summary, detail, last_message: String::new(), has_background_tasks: false, options }
```

- [ ] **Step 6: Route `stop_notification` through the resolver**

In `stop_notification`, replace `project: basename(&cwd), project_dir: cwd,` (currently `main.rs:161-162`) so the function reads:

```rust
    let cwd = v["cwd"].as_str().unwrap_or("").to_string();
    let (project, project_dir) = resolve_project(&cwd);
    Request {
        kind: RequestKind::Notification,
        project,
        project_dir,
        tool: String::new(),
        summary: "Claude is waiting for you".to_string(),
        detail: String::new(),
        last_message: read_last_message(v),
        has_background_tasks: has_background_tasks(v),
        options: Vec::new(),
    }
```

- [ ] **Step 7: Run the full hook suite again**

Run: `cargo test -p hook`
Expected: PASS — both construction sites now use `resolve_project`; existing assertions (`req.project == "Mouse Alerts"`, `req.project == "proj"`, etc.) still hold, plus the five new tests.

- [ ] **Step 8: Commit**

```bash
git add crates/hook/src/main.rs
git commit -m "fix(hook): resolve project name/dir from git root, not raw cwd basename"
```

---

## Post-implementation: rebuild the hook binary (when asked)

This change lives in the **hook** exe, not the daemon — so the daemon does NOT need a rebuild. Rebuild the hook and it takes effect on the next hook event (the exe is invoked fresh per event; no session restart needed). Do this only when the user asks:

```powershell
cargo build --release -p hook   # -> target\release\mouse-alerts-hook.exe
```

Manual check: from a subdirectory (e.g. after `cd app`), trigger a Stop notification (`powershell -File scripts/trigger-alert.ps1 -Kind notification`) and confirm the box shows "Mouse Alerts", and that the peacock band still tints correctly.

---

## Self-Review

**Spec coverage:**
- Resolve from nearest `.git` ancestor, name + dir → Step 3 (`resolve_project_with`/`resolve_project`). ✓
- Both call sites swapped → Steps 5 & 6. ✓
- Fallback to `(basename(cwd), cwd)` → Step 3 final line; tested Step 1 (`falls_back_to_cwd_when_no_git`, `handles_empty_cwd`). ✓
- `.git` file *or* dir via `.exists()` → Step 3 wrapper. ✓
- Walk handles Windows + Unix separators / drive roots via `std::path` → tested Step 1 (`handles_unix_separators`). ✓
- No panic on I/O error (`.exists()` returns false) → Global Constraints; covered by fallback path. ✓
- Only `crates/hook/src/main.rs` changes; no deps → Files + Global Constraints. ✓
- Existing hook tests stay green → Steps 4 & 7 expected output. ✓

**Placeholder scan:** No TBD/TODO; every code step shows complete code and exact commands. ✓

**Type consistency:** `resolve_project_with(cwd: &str, has_git: impl Fn(&std::path::Path) -> bool) -> (String, String)` and `resolve_project(cwd: &str) -> (String, String)` are used identically in the tests (Step 1) and both call sites (Steps 5-6). `basename(&dir)` consumes `&String` → `&str`. ✓
