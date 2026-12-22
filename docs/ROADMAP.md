# Mouse Alerts — Roadmap

Where each feature we've discussed stands. **Shipped** items are live on `main`.
**Planned** items were designed or talked through but not yet built.

---

## Shipped

- At-cursor approval alert, visible over fullscreen video (driven by the `PermissionRequest` hook).
- Adaptive alert: calm one-liner normally; **red + expanded + briefly-held Approve** for dangerous
  actions. Four danger categories (destructive, git/remote, system/install/network, secrets/outside-project).
- **Question alert** (`AskUserQuestion`): shows the actual questions and options; never auto-answered.
- **"Claude is waiting for you"** alert when a turn ends (`Stop` hook) — covers plain-text questions
  and "done, your turn" moments, not just tool approvals.
- **Smart dismiss**: suppressed when you're focused on the project's VS Code window; auto-closes on
  mouse-away (5s past the alert + buffer), on focus-into-VS-Code, or via an × button. Never jams the queue.
- **Answer questions from the alert** (2026-07-01, any terminal since 2026-12): several questions at once,
  pick-many and typed answers, for Claude Code and OMP.
- **Media controls on the alert** (2026-07-01): auto-pause media when a *question* appears and
  resume once it's resolved — staying paused only when you head to the terminal (OK / click into
  VS Code); plus a manual pause/play button. "Waiting" notifications pause only on the OK click.
- **Formatted messages and picture attachments in the alert** (2026-12).
- **Reply to Claude from the alert** (2026-12): the "waiting for you" alert shows what Claude said and
  takes a typed or one-click answer. Sub-agent permission requests stay in the terminal by default.
- **Dock** (2026-12): every running Claude Code and OMP session at the screen edge, and what it is doing.
  Point at one for its current step, to-do list and sub-agents; click it for its whole chat, and write to it.
  The chat can be resized, and a right-click sends a quick message. Works over fullscreen video, not in games.
- **Unread messages** (2026-12): counted on the bubble, marked in the chat, seen once they were on the screen.
- **Messages beside the bubble** (2026-12): the answer to you and progress updates pop up; pointing at one marks it as read.
- **What's playing** (2026-12), with a pause button, in the corner of the chat.
- **Welcome window** (2026-12) on the first start, to set up the agents.
- **OMP** (2026-12): alerts when it's done, questions and approvals, all answerable from the alert.
- **OMP without a terminal** (2026-12): start one from the "+" bubble; live text, stop, model, thinking and `/` commands in the chat.
- **Earlier chats** (2026-12): searchable by folder; read them, and go on with OMP ones in the background.
- **Answering in the chat** (2026-12), with no alert at the mouse while the bubbles are out.
- **End, restart or remove a session** (2026-12) from its chat or bubble.
- **Cache timer, plan usage and project icons** (2026-12).
- **Eight themes for every window** (2026-12), each with its own bubble shape. The settings moved into the dock's window.
- **Starting an agent in three steps** (2026-12): folder, program, and a role with its own instructions.
- **Dock on any edge or in a corner** (2026-12), moved by a small grab bar.
- **Plan and helpers above the message field** (2026-12); each half of a bubble shows its own card.
- Never auto-approves; fail-safe to the terminal if anything goes wrong.
- Watched tools: Bash, **PowerShell**, Write, Edit, NotebookEdit, WebFetch, AskUserQuestion.
- Autostarts at login (system-tray app).

---

## Planned (not yet built)

### 1. More from the dock
- **Sub-agents that are stuck** on an approval, shown on their agent's mark.
- The same list on a phone.
- **Claude Code without a terminal**, as OMP can.

### 2. Peacock color-coding
- Tint each alert/bubble by the project's **Peacock** color (read `peacock.color` from the project's
  `.vscode/settings.json`) so you can tell at a glance which repo is asking.
- **Stretch**: drive/pulse the VS Code window color in real time (mirror or animate Peacock).

### 3. Themes
- Let the user make their own from the shared colors in `theme.css`.

### 4. Richer approval detail
- An optional, more-detailed view of what a tool will do, beyond the one-line summary (dangerous
  actions already show the full command; this is for getting more on non-dangerous ones on request).

### 5. Cross-project direction
- With two or more project windows open, a stronger "go to project X" cue when an alert comes from a
  different window than the one you're in. (The alert already shows the project name; this makes the
  hand-off more directed.)

---

## Known issues / cleanups

- **Subdirectory cwd → wrong project name.** When a command runs from a subfolder (e.g.
  `.../Mouse Alerts/app`), `basename(cwd)` makes the project `app`, so VS Code-title suppression may
  not match and the alert shows when it should be suppressed. Fix: derive the project from the git root
  rather than the raw cwd.
- **Diagnostic leftovers.** `scripts/notify-log.ps1` and the hook's `%TEMP%\mouse-alerts-hook.log`
  logging are still in place — handy for troubleshooting, trim when no longer needed.
