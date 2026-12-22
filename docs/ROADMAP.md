# Mouse Alerts — Roadmap

Where each feature we've discussed stands. **Shipped** items are live on `main`.
**Planned** items were designed or talked through but not yet built.

---

## Shipped

- At-cursor approval box, visible over fullscreen video (driven by the `PermissionRequest` hook).
- Adaptive box: calm one-liner normally; **red + expanded + briefly-held Approve** for dangerous
  actions. Four danger categories (destructive, git/remote, system/install/network, secrets/outside-project).
- **Question box** (`AskUserQuestion`): shows the actual question + option labels and defers to the
  terminal so it's never auto-answered.
- **"Claude is waiting for you"** alert when a turn ends (`Stop` hook) — covers plain-text questions
  and "done, your turn" moments, not just tool approvals.
- **Smart dismiss**: suppressed when you're focused on the project's VS Code window; auto-closes on
  mouse-away (5s past the box + buffer), on focus-into-VS-Code, or via an × button. Never jams the queue.
- **Click-to-answer a question from the box** (2026-07-01): click an option card and it answers
  Claude's live terminal picker via a synthesized keystroke — works from *any* focused window
  (over fullscreen video, in the browser), targeting the project's VS Code window and returning
  focus afterward. Single-select single-question only (multi-select/multi-question defer to the
  terminal); safely disabled unless exactly one project VS Code window is found.
- **Media controls on the box** (2026-07-01): auto-pause media when a *question* appears and
  resume once it's resolved — staying paused only when you head to the terminal (OK / click into
  VS Code); plus a manual pause/play button. "Waiting" notifications pause only on the OK click.
- **Reply to Claude from the box** (2026-12): the "waiting for you" box shows what Claude said and
  takes a typed or one-click answer. Sub-agent permission requests stay in the terminal by default.
- **OMP** (2026-12): alerts when it's done, questions and approvals, all answerable from the box.
- Never auto-approves; fail-safe to the terminal if anything goes wrong.
- Watched tools: Bash, **PowerShell**, Write, Edit, NotebookEdit, WebFetch, AskUserQuestion.
- Autostarts at login (system-tray app).

---

## Planned (not yet built)

### 1. Bubble dock — the big one
- **Minimize to a bubble** instead of closing: the box slides to the **middle-left edge** (or bottom)
  of the main monitor and parks there.
- **Parked but still answerable**: a bubble stays live — click it to re-expand and Approve/Deny. This
  needs the real concurrency change (today the daemon shows **one box at a time**).
- **Multiple alerts at once**: bubbles stack so alerts pile up while you're heads-down (e.g. gaming),
  and you clear them when you get a second.
- **In-the-moment choice**: a sleek way to decide, as a box leaves, whether to *dock* it (keep it) or
  *flick it aside* (drop to the terminal).
- **Tiny reduced indicator**: a small "you have to answer" dot/bubble near the cursor for the
  lightweight case (e.g. while you're in VS Code).
- Color-coded bubbles (see Peacock).

### 2. Peacock color-coding
- Tint each box/bubble by the project's **Peacock** color (read `peacock.color` from the project's
  `.vscode/settings.json`) so you can tell at a glance which repo is asking.
- **Stretch**: drive/pulse the VS Code window color in real time (mirror or animate Peacock).

### 3. Themes
- User-customizable look & feel via the existing `--ma-*` CSS theme contract (the UI was built
  theme-ready from the start). Ship a few presets + a way to pick one.

### 4. Richer approval detail
- An optional, more-detailed view of what a tool will do, beyond the one-line summary (dangerous
  actions already show the full command; this is for getting more on non-dangerous ones on request).

### 5. Cross-project direction
- With two or more project windows open, a stronger "go to project X" cue when an alert comes from a
  different window than the one you're in. (The box already shows the project name; this makes the
  hand-off more directed.)

### 6. Smarter "waiting" alert
- The `Stop` payload carries `last_assistant_message`. Use it to **show the actual question** in the
  box, and/or fire **only on real questions** (detect a question in the message) instead of on every
  turn-end.

---

## Known issues / cleanups

- **Subdirectory cwd → wrong project name.** When a command runs from a subfolder (e.g.
  `.../Mouse Alerts/app`), `basename(cwd)` makes the project `app`, so VS Code-title suppression may
  not match and the box shows when it should be suppressed. Fix: derive the project from the git root
  rather than the raw cwd.
- **Diagnostic leftovers.** `scripts/notify-log.ps1` and the hook's `%TEMP%\mouse-alerts-hook.log`
  logging are still in place — handy for troubleshooting, trim when no longer needed.
