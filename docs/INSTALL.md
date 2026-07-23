# Mouse Alerts — Installation Guide

Mouse Alerts is a two-part tool:

1. **Hook client** (`mouse-alerts-hook.exe`) — a small stdin/stdout binary that Claude Code or
   Codex calls before each tool use.
2. **Daemon** (the Tauri tray app) — receives hook payloads over a named pipe, shows a
   decision box near the cursor, and returns the user's choice to the hook.

---

## 1. Build

### Hook client

```
cargo build --release -p hook
```

Produces: `target\release\mouse-alerts-hook.exe`

### Daemon (tray app)

```
cd app
npm install
npm run tauri build
```

Produces an installer and standalone exe under `app\src-tauri\target\release\`.

During development you can run the daemon without a full build:

```
cd app
npm run tauri dev
```

> **Two daemon builds:** `npx tauri build --no-bundle` is the dev/daily build (no
> self-update). The *shared* build that others install is `npx tauri build --features
> updater` and is published as a signed GitHub Release — see
> [RELEASING.md](RELEASING.md).

---

## 2. Register the hook in Claude Code

> **Easiest:** left-click the tray icon → **General** → **Set up Claude Code
> integration**. That writes the hook block below into `~/.claude/settings.json`
> for you (backing up the old file to `settings.json.bak`). The manual steps below
> are the fallback / reference. Restart your Claude Code sessions afterward.

Open `C:\Users\sager\.claude\settings.json` and add (or merge into) the `hooks` key:

```json
{
  "hooks": {
    "PermissionRequest": [
      {
        "matcher": "Bash|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "C:\\Users\\sager\\Git Repos\\Mouse-Alerts\\target\\release\\mouse-alerts-hook.exe",
            "args": []
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "C:\\Users\\sager\\Git Repos\\Mouse-Alerts\\target\\release\\mouse-alerts-hook.exe",
            "args": []
          }
        ]
      }
    ]
  }
}
```

Two events drive the tool:

- **`PermissionRequest`** — fires when Claude Code would otherwise show a permission prompt;
  this is what pops the approve/deny box. The matcher covers every tool that can modify files,
  run shell commands, fetch the network, or prompt you directly. Adjust the path if you built
  to a different location.
- **`Stop`** — fires when Claude finishes a turn; the hook uses it to show the *"Claude is
  waiting for you"* nudge. `Stop` takes no matcher (it always fires), so it's registered with
  a bare `hooks` array.

> **Important — use `PermissionRequest`, not `PreToolUse`.** The hook emits
> `PermissionRequest`-shaped decision JSON (`decision.behavior` = `allow`/`deny`). Registered
> under `PreToolUse` the decision is ignored and **no box appears**. `PermissionRequest` only
> fires when a tool would actually prompt you — tools already auto-allowed by your
> `permissions` rules never reach the hook (and so never show a box), which is by design.

> **Critical on Windows — keep `"args": []`.** Without it, Claude Code runs the command in
> *shell form* through Git Bash (`git-bash.exe -c "<command>"`). Because the path contains a
> space (`Git Repos`) and backslashes, Git Bash mangles it into `C:UserssagerGit: command not
> found` and the hook exits 127 — Claude Code then shows a **hook error** (most visible on the
> `Stop` hook, which fires every turn) and **no box ever appears**. Adding `"args": []` switches
> to *exec form*, spawning the `.exe` directly with no shell, which handles the spaced path
> correctly. (Equivalent alternative: wrap the whole path in escaped quotes inside `command`.)
>
> **Path note:** the example uses this repo's folder name. If you cloned to a path with a
> space (e.g. `Git Repos\Mouse Alerts`) rather than a hyphen, match the actual location.

**The daemon (tray app) must be running** for the approval box to appear. If the daemon is
not reachable the hook fails safe: it exits with the `ask` decision so Claude Code shows its
own built-in prompt rather than silently auto-approving.

The daemon now registers itself to **autostart at login**, so after your first manual launch
it will be present whenever you start a session.

### Register the hook in Codex (CLI and VS Code)

Left-click the tray icon → **General** → **Set up Codex integration**. Mouse Alerts merges its
entries into `~/.codex/hooks.json`, backing up an existing file as `hooks.json.bak`. Codex's
CLI and VS Code extension share this configuration, so one setup covers both. Restart Codex,
then run `/hooks` once to review and trust the new hooks.

The generated handlers cover `PermissionRequest` for `Bash`, `apply_patch`, `Edit`, and
`Write`, plus `Stop`. Codex uses shell-form hook commands, so Mouse Alerts quotes the Windows
path and appends `--provider codex` to give the shared binary provider-appropriate wording.
The hook format and trust workflow follow the [official Codex hooks documentation](https://learn.chatgpt.com/docs/hooks).

### Watch Codex Cloud tasks (optional)

Turn on **General → Watch Codex Cloud** to poll the signed-in CLI every 30 seconds. The watcher
alerts when a recent task completes, fails, or needs input; it persists state in
`%APPDATA%\mouse-alerts\codex-cloud-state.json` to avoid duplicate notifications. The initial
poll establishes a baseline and does not alert for already-finished tasks.

This feature uses the experimental `codex cloud list --json` command and is deliberately off
by default. It can use either a normal `codex.exe` on `PATH` or the binary bundled with the
Codex VS Code extension. Sign in to Codex before enabling it. ChatGPT's own desktop/web
notifications can remain enabled as an independent fallback.

---

## 3. Config file (optional)

The daemon loads risk-classifier patterns from:

```
%APPDATA%\mouse-alerts\config.toml
```

The file is **optional** — if absent (or unparseable) all pattern lists (and `path_tools`)
fall back to their compiled-in defaults. You only need to create it when you want to
override a category.

### Pattern lists and defaults

| Key | What it flags | Defaults |
|---|---|---|
| `destructive_patterns` | Destructive file operations | `rm `, `rm -rf`, `rmdir`, `del `, `remove-item`, `rd /s`, `truncate` |
| `git_patterns` | Dangerous git operations | `push --force`, `push -f`, `reset --hard`, `git clean`, `branch -d`, `push --delete`, `tag -d` |
| `system_patterns` | Package installs / network / system | `npm install`, `npm i `, `pip install`, `cargo install`, `winget install`, `curl `, `invoke-webrequest`, `iwr `, `sudo `, `reg add`, `reg delete`, `sc delete`, `sc stop`, `new-service` |
| `secret_patterns` | Credential / secret paths | `.env`, `.credentials`, `id_rsa`, `.pem`, `.key`, `secrets` |
| `path_tools` | Tools whose `detail` is a file path (outside-project check) | `Write`, `Edit`, `NotebookEdit` |
| `suppress_in_vscode` | If `true`, defer to the terminal while that project's VS Code window is focused | `false` (always show the box) |
| `codex_cloud_enabled` | Poll the signed-in Codex Cloud task list for completion/input/failure transitions | `false` |

Matching is case-insensitive substring search against the tool's detail string.

### Sample config.toml

Providing a list for a category **replaces** the default for that category; omitted
categories keep their defaults.

```toml
# %APPDATA%\mouse-alerts\config.toml

# Add project-specific destructive patterns on top of defaults.
destructive_patterns = [
  "rm ",
  "rm -rf",
  "rmdir",
  "del ",
  "remove-item",
  "rd /s",
  "truncate",
  "drop table",      # extra: SQL drops
]

# Use the defaults for all other categories (omit them entirely).
```

---

## 4. Suppression (opt-in, off by default)

By default the box shows for **every** approval — this is the safest behavior and means you
never miss a prompt.

If you set `suppress_in_vscode = true` in `config.toml`, the daemon will instead stay silent
when the **focused window belongs to VS Code in the same project directory** — i.e. when you
are actively watching Claude work in its own editor. In that case the hook returns `ask`,
falling through to Claude Code's built-in prompt.

> **Why it's off by default:** your VS Code window title usually contains the project name,
> and VS Code frequently holds OS focus in the gaps of normal use (right after you send a
> message, before you've turned back to your video). With suppression on, those moments
> silently route approvals to the terminal and you can miss them. Leave it off unless the
> redundant box while you're heads-down in the editor genuinely bothers you.

The tool **never auto-approves**, regardless of this setting. Every decision requires an
explicit click (Allow / Deny) in the box.
