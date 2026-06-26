# Mouse Alerts — Design

**Date:** 2026-06-25
**Status:** Approved design, pre-implementation

## Problem

The user vibe-codes with Claude Code (the terminal CLI, running inside the VS Code
integrated terminal) on a second monitor while watching video or working on another
project on the main monitor. During the "work through the plan" phase the work is mostly
repeated approvals, so the user isn't watching closely. They frequently miss that Claude
is waiting for an approval. The existing workaround (remote-control mode → Chrome
notification) is unreliable.

## Goal

When Claude Code needs an approval, show a small box **at the mouse cursor** — visible
even over fullscreen video — that the user can approve/deny with one click, without
having to be looking at the terminal. Highlight dangerous actions so they don't get
waved through by reflex. Stay out of the way when the user is already looking at the
relevant VS Code window.

## Non-negotiable principles

- **The tool never decides anything on its own.** Every prompt Claude would show today,
  the user sees. No auto-approve in v1. (Auto-allow rules are a future opt-in setting.)
- **Fail safe.** If anything in the tool breaks, fall back to Claude's normal terminal
  prompt — never silently auto-approve and never hard-block the user.

## Tech stack

Reuse the user's existing **Tauri v2** stack from their "Startup Loading Bar" app:

- **Rust** core (native window control, Win32 access, pipe IPC, risk classification, config).
- **WebView2** frontend: **vanilla TypeScript + Vite**, plain **CSS** with a
  custom-property theme contract.
- **`serde` / `toml`** for config.
- Inline **`dwmapi.dll` FFI** for the frameless rounded-corner window (already proven in
  the user's other app).
- **Windows 11 only**, x64.
- Testing: **`cargo test`** (Rust) + **Vitest / happy-dom** (TS).

Validated empirically: a Tauri/WebView2 always-on-top window draws correctly over a
fullscreen YouTube video (user confirmed with their existing app's demo mode).

## Architecture — one Tauri project, two binaries

### 1. `mouse-alerts` — the daemon (system-tray app, always running)

- Lives in the system tray, started at login.
- Holds a **pre-built, hidden, frameless, always-on-top** box window so it can be shown
  instantly (kept warm — no cold start per approval).
- Listens on a **local named pipe** for requests from the hook client.
- On request: classifies risk, decides whether to suppress (see Suppression), positions
  the box at the cursor, shows it, waits for the click, replies over the pipe.

### 2. `mouse-alerts-hook` — the hook client (tiny, run by Claude Code per `PreToolUse`)

- Reads the hook JSON from **stdin** (tool name, tool input, cwd, transcript path, etc.).
- Sends the relevant fields to the daemon over the named pipe.
- **Blocks** until the user clicks.
- Prints the resulting permission decision (allow / deny / ask) as the hook's JSON output
  and exits. Does no UI, so it stays fast.

### Wiring

A `PreToolUse` hook entry in Claude Code's `settings.json` runs `mouse-alerts-hook`.
Scoped to the tools Claude normally prompts on (see "Which tools trigger a box").

## Approval lifecycle (data flow)

```
Claude wants to run a tool
  → PreToolUse hook runs mouse-alerts-hook
  → hook sends {project, tool, summary, command/path, foreground info needs} over pipe
  → daemon: classify risk + check suppression
       → suppressed?  reply "ask" immediately (normal terminal prompt happens)
       → otherwise: position box at cursor, show on top
  → user clicks Approve / Deny
  → daemon replies over pipe
  → hook prints decision JSON → Claude proceeds (allow) or is told it was blocked (deny)
```

## Which tools trigger a box

The box mirrors **exactly what Claude Code prompts for today** — nothing more, nothing
less. The hook is scoped to the tools that normally require approval (e.g. **Bash,
Write, Edit, NotebookEdit, WebFetch**, and prompting MCP tools). Pure reads
(**Read, Glob, Grep, TodoWrite**) are *not* approvals today and are left exactly as
Claude already handles them — the tool does not insert itself there.

> Explicitly rejected: popping a box for literally every tool action (including each file
> read). That would be a flood and would make Claude start prompting for things it never
> prompts for today.

## The box (adaptive UI)

### Content
- **Project header** — the name of the project/repo the request came from (from the
  request's working directory). Lets the user tell which repo needs them when multiple
  are open.
- **One-line summary** — Claude's own short description of the action (e.g. "Run the test
  suite") next to the action target (e.g. `Bash: npm test`). This description is provided
  in the hook payload.
- **Approve** / **Deny** buttons.

### Normal vs dangerous
- **Normal action:** compact — header + one-liner + big Approve/Deny. Glance and click.
- **Dangerous action** (any configured danger category matches): box is **red**,
  **auto-expanded** to show the full command/path, and Approve is a **deliberate
  second-state** (e.g. briefly disabled / requires a confirm) so reflex-clicking can't
  fast-approve something like `rm -rf`.

### Positioning & dismissal
- Appears **near** the cursor but **offset**, so the Approve button is not directly under
  the pointer (prevents accidental approval).
- **If ignored, it waits** — no auto-decision, no timeout. Same as the terminal today.

## Risk classification

Runs in the daemon, driven by an editable **TOML config**. Ships with sensible defaults.
Four default danger categories (all enabled by default):

1. **Destructive file ops** — `rm`, `rmdir`, `del`, `Remove-Item`, `rm -rf`, truncation,
   mass renames.
2. **Git / remote danger** — `git push --force`, `git reset --hard`, `git clean`, branch/
   tag deletion, publishing.
3. **System / install / network** — package installs (npm/pip/cargo/winget), running
   downloaded scripts, `curl`/`Invoke-WebRequest` piped to a shell, registry/service
   edits, admin/sudo.
4. **Secrets & outside-project paths** — reading/writing credential files
   (`.env`, keys, `.credentials`), or any write landing **outside** the request's project
   folder.

## Deny behavior

v1: **Deny blocks that one tool call** — Claude is told it was denied and continues, the
same as answering "no" in the terminal today. (Deny-with-typed-reason is a possible v2.)

## Q&A (Claude asking the user a question)

Claude's questions arrive through a different channel than approvals, and the approval
channel can only say allow/deny — it **cannot submit the user's chosen answer** back to
Claude. So in v1 the Q&A box is purely an **attention nudge**: a minimal box reading
*"Claude has a question for you"* with a single **OK** button. Clicking OK dismisses it
and the user answers in the terminal. No options are shown (un-clickable options would be
pointless). True click-to-answer-from-the-box is a possible v2, with the honest caveat
that it would require fragile terminal keystroke simulation.

## Suppression — stay silent when the user is already looking at the right window

The instant a request arrives, the daemon checks the **foreground window** (Win32
`GetForegroundWindow` → process + window title).

Rule: **stay silent only when the foreground window is the *same project's* VS Code
window that is asking.** Otherwise show the box.

- Looking at Project B's window, Project B asks → **silent** (already there).
- Looking at Project A's window, **Project B** asks → **box pops**, labeled "Project B",
  directing the user to switch. (Supports the multi-repo / work-while-waiting workflow.)
- Foreground is a video / browser / anything else → **box pops**.

**Window→project matching (heuristic, documented honestly):** VS Code puts the workspace
folder name in its title bar (e.g. "… — Mouse Alerts — Visual Studio Code"); the request
carries its project folder name; the daemon matches on that. This is title-text matching,
not a guaranteed link — very similar repo names could occasionally misjudge. Worst case it
errs toward *showing* a box rather than hiding one (the safe direction).

**Known limitation:** Windows can tell us *VS Code is focused* but not *which pane inside
VS Code* (terminal vs editor). So suppression is per-window, not per-pane. Edge case: VS
Code focused but the user is reading code, not the terminal, could miss a prompt — matches
the user's stated request; a future config toggle can change it.

## Theming (designed for now, built later)

The box renders entirely through a **CSS custom-property theme contract** (reusing the
pattern from the user's other app's `--bar-*` / `--cc-*` variables): e.g. `--ma-bg`,
`--ma-fg`, `--ma-accent`, `--ma-danger`, `--ma-radius`, `--ma-font`, plus button styling.

- **No hardcoded colors in markup** — everything flows through the contract.
- **Normal and danger states are semantic variables**, so a future theme can restyle both
  the calm and the scary box without touching logic.
- A **default theme ships built-in**; a theme is just a named set of variable values,
  selectable from config later.

Only the contract + default theme are built in v1. No additional themes yet.

## Error handling

- **Daemon down / pipe dead** → hook returns **"ask"** → user gets Claude's normal
  terminal prompt. Never stuck, never silently auto-approved.
- **Malformed request** → hook returns **"ask"**.

## Testing

- **Rust (`cargo test`):** risk classifier (each danger category + safe cases), pipe
  message encode/decode, foreground-window→project matching logic, hook stdin→decision
  flow with the daemon mocked.
- **TS (Vitest + happy-dom):** box rendering — compact vs expanded/red, project header,
  one-line summary, Q&A "OK" box, button states, dangerous-action confirm delay,
  theme-variable application.
- **Manual:** box drawing over fullscreen video (already pre-validated by the user).

## Explicitly out of scope for v1

- Auto-allow rule learning / any auto-approval.
- Transcript-based richer summary (planned v2 — read the session transcript the hook
  already points at to show Claude's reasoning; no API cost). The box is built to leave
  room for an "expand for detail" affordance.
- Click-to-answer Q&A from the box.
- Deny-with-typed-reason.
- Additional themes (contract is in place; themes come later).
- **Peacock color matching (planned v2 — cheap, architecture already supports it).** When
  the user color-codes VS Code windows with the Peacock extension, Peacock stores the
  chosen color in that project's `.vscode/settings.json` as `peacock.color` (plus
  `workbench.colorCustomizations`). The daemon already knows each request's project
  directory, so it can read that file and override `--ma-accent` for the box, tinting the
  alert to match the window it points you to. Optional attention-pulse uses the same color
  via a CSS animation on **our** box. Explicitly NOT in scope: reimplementing Peacock's
  window coloring (just consume Peacock's stored color), and pulsating VS Code's *own*
  window in real time (impractical — VS Code theming is file-driven with no external
  animation API; would thrash settings/git and require a separate VS Code extension).
- Exclusive-fullscreen games (DirectX), multi-machine/remote, sound alerts,
  per-pane (terminal-vs-editor) suppression.
