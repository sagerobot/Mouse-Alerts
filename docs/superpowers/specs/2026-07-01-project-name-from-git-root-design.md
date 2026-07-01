# Project Name From Git Root — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/project-name-from-git-root`

## Goal

The alert box shows the wrong project name when a Claude Code session's working
directory is a **subdirectory** of the project. The name is derived as
`basename(cwd)`, so a session whose `cwd` is `…/Mouse Alerts/app` shows **"app"**
instead of **"Mouse Alerts"**. Resolve the project from the **git root** instead,
so the name (and the path used downstream) reflect the actual project regardless of
which subdirectory the session sits in.

This is harmless in normal usage (a user's session cwd stays at the project root)
but recurs during agentic work that `cd`s into subdirectories. See the pinned
memory `hook-project-name-from-git-root`.

## Decisions (from brainstorming)

| Area | Decision |
|---|---|
| Scope | Resolve the git root **once** and use it for **both** the project `name` and `project_dir`. |
| Why both | `project_dir` feeds `peacock::resolve` (reads `<project_dir>/.vscode/settings.json`, which lives at the **root**) and the project `name` feeds the "matching VS Code window" suppression (the workspace title matches the root name). Using the root fixes all three: label, peacock band color, and VS-Code-match — from a subdir. |
| Root marker | Nearest ancestor containing a `.git` **entry** (file *or* directory, so git worktrees/submodules resolve). |
| How to find it | Walk `Path::ancestors()` from `cwd` in-process. No `git` CLI, no `git2` dependency. |
| Fallback | If no `.git` is found anywhere up the tree (or `cwd` is empty / a filesystem error occurs), fall back to **today's** behavior: `(basename(cwd), cwd)`. Never panics. |
| Location | `crates/hook` — the binary that turns the payload `cwd` into a `Request`, where both call sites already live. |

## Non-goals (YAGNI / deferred)

- **Other root markers** (e.g. `Cargo.toml`, `package.json`, `.hg`). `.git` covers
  the overwhelming majority of Claude Code projects; adding more markers is
  speculative. If a real need arises it is a trivial extension of the predicate.
- **Changing the daemon/server or protocol.** The resolution happens entirely in
  the hook; the wire `Request` shape (`project`, `project_dir`) is unchanged.
- **Caching.** A few `.exists()` syscalls per hook fire is negligible.

---

## Architecture

Two new functions in `crates/hook/src/main.rs`, next to the existing `basename`:

```rust
/// Walk up from `cwd`; the project root is the nearest ancestor for which
/// `has_git` is true. Returns `(project_name, project_dir)` — the root's
/// basename and full path. Falls back to `(basename(cwd), cwd)` when no
/// ancestor qualifies. Pure: the filesystem check is injected as `has_git`.
fn resolve_project_with(cwd: &str, has_git: impl Fn(&std::path::Path) -> bool) -> (String, String) {
    for anc in std::path::Path::new(cwd).ancestors() {
        if anc.as_os_str().is_empty() { continue; }
        if has_git(anc) {
            let dir = anc.to_string_lossy().into_owned();
            return (basename(&dir), dir);
        }
    }
    (basename(cwd), cwd.to_string())
}

/// Real wrapper: an ancestor qualifies iff it contains a `.git` entry
/// (file or directory — file covers worktrees/submodules).
fn resolve_project(cwd: &str) -> (String, String) {
    resolve_project_with(cwd, |p| p.join(".git").exists())
}
```

`Path::ancestors()` yields `cwd`, its parent, grandparent, … up to the filesystem
root, handling Windows drive roots and mixed `\`/`/` separators via `std::path`.
Each yielded ancestor is a slice of the original `cwd` string, so the returned
`project_dir` preserves the original path style.

## Data flow

Unchanged except the two construction sites. Replace:

- `parse_hook_input` (currently `main.rs:44`):
  `Request { … project: basename(&cwd), project_dir: cwd, … }`
  →
  ```rust
  let (project, project_dir) = resolve_project(&cwd);
  Request { … project, project_dir, … }
  ```
- `stop_notification` (currently `main.rs:161`): the same substitution.

Downstream (`server`, `presenter`, `peacock`, the box) needs **no changes** — it
already reads `req.project` / `req.project_dir`; those values are simply more
correct now.

## Error handling

- `.exists()` returns `false` on any I/O error, so a permissions error or a
  vanished directory just means "not the root here" and the walk continues, then
  falls back. No `unwrap`, no panic.
- Empty `cwd` → `ancestors()` yields the empty path (skipped) → fallback
  `(basename("") = "", "")`, identical to today.

## Testing

**Rust unit tests (`crates/hook`)** on the pure `resolve_project_with` with an
injected `has_git` predicate — no real filesystem needed:

1. **`.git` at cwd itself** → returns `(basename(cwd), cwd)` (predicate true for the
   first ancestor).
2. **`.git` several levels up** → e.g. `cwd = C:\Users\me\Mouse Alerts\app\src`,
   predicate true only for `…\Mouse Alerts` → returns `("Mouse Alerts", "…\Mouse Alerts")`.
   Asserts both the name and the resolved dir.
3. **No `.git` anywhere** (predicate always false) → fallback `(basename(cwd), cwd)`.
4. **Empty cwd** → `("", "")`.
5. **Unix-style path** with `.git` up the tree (e.g. `/home/me/proj/sub`, true only
   for `/home/me/proj`) → `("proj", "/home/me/proj")` — confirms separator handling.

**Backward-compat check:** the existing hook tests construct payloads whose `cwd`
is already the repo root or a non-existent absolute path. With the real
`resolve_project`, the former resolves to itself (basename unchanged) and the
latter finds no `.git` and falls back to `basename(cwd)` — so every existing
assertion holds unchanged.

**Manual (after rebuild):** from a subdir, trigger a Stop notification (or use
`scripts/trigger-alert.ps1`) and confirm the box shows the repo name, not the
subdir; confirm the peacock band still tints correctly.

## Affected files

- `crates/hook/src/main.rs` — add `resolve_project_with` + `resolve_project`;
  swap the two `basename(&cwd)` / `project_dir: cwd` sites; add the unit tests.

No other crate, the daemon, the protocol, or the frontend is touched.
