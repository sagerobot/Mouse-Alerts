# Mouse Alerts

**An approval box that appears at your mouse cursor — even over fullscreen video — so you never miss a Claude Code, Codex or OMP prompt again.**

When you vibe-code with an agent on a second monitor and watch something on your main screen, it's easy to miss that it is waiting for you to approve a tool. Mouse Alerts replaces the agent's approval prompt with a small box that pops up **right where your mouse is**, on top of everything (including fullscreen YouTube/Netflix/VLC). You approve or deny with one click, and dangerous actions are highlighted so you actually look before clicking.

![A normal approval and a dangerous one, over a video](docs/images/approvals.webp)

> Windows 11 only. Built with Tauri v2 (Rust + WebView2 + TypeScript).

---

## What it does

- **Box at your cursor, over fullscreen video.** A frameless, always-on-top window appears at the mouse the instant Claude needs approval.
- **Adaptive detail.** Normal actions get a calm one-liner with **Approve** / **Deny**. Dangerous actions turn **red**, auto-expand to show the full command, and briefly disable Approve so you can't reflex-click something destructive.
- **Four danger categories** (all editable): destructive file ops, risky git/remote actions, system/install/network commands, and secrets / writes outside the project folder.
- **Knows which project is asking.** The box shows the project name, so when you have two repos open it tells you where to go.
- **Shows every approval by default.** The box pops for every prompt so you never miss one. (Optional: set `suppress_in_vscode = true` to stay silent while you're looking at that project's own VS Code window or OMP terminal tab.)
- **Reply from the box.** When the agent finishes and is waiting for you, the box shows what it said and a field to answer in. Press Enter and it carries on, without you leaving your video. You can attach pictures too. (Claude Code and OMP.)
- **Shows all your agents at once.** Push the mouse to the left edge of the screen and a bubble slides out for each Claude Code and OMP session: working, needs you, finished or stopped. Point at one to see what it is doing right now, its to-do list and its sub-agents. The rest of the time nothing shows, except a small curve at the edge while someone is waiting for you: orange for a question or approval, green for something finished you haven't seen. Drag the bubbles to another edge if you like; they stay away from full-screen games and video. Turn it off under **Focus** in the settings.
- **Chat without the terminal.** Click a bubble to open that agent's whole conversation, with the pictures you sent and the ones it looked at, and write to it, even while it is working. It pops out of the dock; press Enter to send and it tucks itself away again, or pin it to keep it open. Drag its edges to make it the size you like. For a quick follow-up, right-click the bubble and type. It all works over fullscreen video, and stays out of the way in fullscreen games. An agent that is asking you something brings its box back instead, even after you closed it. All of it is read from the files Claude Code and OMP already keep on your PC.
- **Leaves you alone about sub-agents.** Only the agent you're talking to pops a box. When it is just waiting for its helpers, nothing pops until they're all done.
- **Queues, never collides.** If two projects need approval at once, the boxes show one at a time, approvals before "waiting for you" notices. An agent that finishes ten turns while you're away leaves one notice, not ten.
- **Your click answers the box you clicked.** A box ignores clicks for a moment after it appears under your cursor, and the second half of a double-click can't approve the next request.
- **Pauses your video when you come back.** When Claude finishes a turn or asks a question and you click **OK** on the box, it can pause whatever's playing and drop it out of fullscreen — so you land back at the terminal without fumbling. The exit-fullscreen part is off by default, and a one-switch **Game Mode** disables both while you game. Ignoring an alert leaves your video untouched, and tool approvals never pause it.
- **Never auto-approves.** The tool itself makes no decisions. If anything goes wrong (daemon down, etc.) it safely falls back to the normal terminal prompt — you're never stuck and never silently approved.
- **Repairs itself.** If the box fails to come up, the app rebuilds it within seconds, and hands the question to the terminal if it can't.
- **Autostarts at login.** Runs quietly in your system tray.
- **Codex Cloud watcher (optional).** Polls the signed-in Codex CLI every 30 seconds and alerts once when a cloud task completes, fails, or needs input. It is off by default because `codex cloud` is experimental.

---

## How it works

Mouse Alerts has two pieces and hooks into Claude Code or Codex's built-in
`PermissionRequest` hook (plus `Stop` for the waiting nudge):

```
Claude or Codex needs approval for a tool (Bash, Write, Edit, ...)
   │
   ▼
The agent runs  mouse-alerts-hook.exe     ← tiny, registered in its hook JSON
   │  (sends the tool details over a local named pipe)
   ▼
The daemon (system-tray app)              ← always running
   • classifies risk
   • if you're already in that project's VS Code window → defers to terminal
   • otherwise shows the box at your cursor
   │
   ▼
You click Approve / Deny
   │
   ▼
The decision flows back through the hook to the agent
```

Your click **is** the decision — the terminal prompt does not also appear. The terminal only takes over in the two deliberate fallback cases: when the box is suppressed (you're in that project's window) or when something is wrong (fail-safe).

For replies, the app also installs a small Claude Code plugin ([`claude-mod/`](claude-mod/hooks/register.js), under 100 lines). When a turn ends it waits for what you type in the box and submits it to that session as your prompt. If you answer in the terminal instead, it closes the box. Claude Code marks these prompts in the terminal as coming from the mouse-alerts plugin.

Pictures you attach are saved in `%APPDATA%\mouse-alerts\pictures` and deleted after a week. OMP gets the picture in your message. A Claude Code plugin can't do that, so Claude is told where the file is and opens it; the plugin lets it open those files without asking you.

OMP needs only one small extension ([`omp-extension/`](omp-extension/index.js)), which sends its alerts and carries your answers back. OMP's own prompt stays open as well; answer in either place.

---

## Install

1. Download the installer from the **[latest release](https://github.com/sagerobot/Mouse-Alerts/releases/latest)** and run it. It isn't signed, so Windows may show a warning: choose **More info → Run anyway**.
2. Start **Mouse Alerts** from the Start menu. It sits in the system tray and starts at login from then on.
3. Left-click the tray icon → **General**, then set up the Claude Code, OMP and/or Codex integration. The app merges into `~/.claude/settings.json` and `~/.codex/hooks.json`, and keeps a backup of each. For Claude Code it also adds the reply plugin in `~/.claude/skills/mouse-alerts`. For OMP it adds an extension in `~/.omp/agent/extensions/mouse-alerts`.
4. Right-click the tray icon → **Test box** to see one.

### Building it yourself

```sh
cargo build --release -p hook                             # the hook the agent runs
cd app && npm install && npx tauri build --no-bundle      # the daemon
```

Then run `target\release\app.exe`. See **[docs/INSTALL.md](docs/INSTALL.md)** for the details and for setting up the hooks by hand.

> **Rebuilding the daemon later:** always use the Tauri CLI — `cd app && npx tauri build --no-bundle` — and **stop the running daemon first** (it locks `target\release\app.exe`). Plain `cargo build --release` produces a broken *dev-mode* binary whose UI can't load (a blank "can't reach localhost" page). See [CLAUDE.md](CLAUDE.md) for the full build/deploy notes.

Hook changes take effect after restarting the relevant agent session. Codex also requires a one-time hook review via `/hooks`.

### Codex Cloud

Enable **General → Watch Codex Cloud** to receive completion/failure/input alerts for hosted tasks. Mouse Alerts runs `codex cloud list --json --limit 20`, keeps a local state file so it does not repeat alerts, and treats the first result as a baseline so old tasks do not all pop at once. The Codex CLI (or the Codex VS Code extension's bundled CLI) must be installed and signed in.

This is a polling integration because the [official Codex Cloud documentation](https://developers.openai.com/codex/cloud) does not currently document a task-completion webhook. ChatGPT desktop/web notifications remain a useful independent fallback.

---

## Updating

Quit Mouse Alerts from the tray, then download and run the newer installer. The in-app updater is
written but still switched off ([docs/RELEASING.md](docs/RELEASING.md)).

---

## Using it

Once installed, just use Claude Code normally. When it needs approval:

- **Calm box** — `Project · Bash: run the tests` with **Approve** / **Deny**. Glance, click.
- **Red box** — a dangerous action; the full command and the reason(s) are shown, and Approve is held for a moment.
- **Question** — when Claude Code or OMP asks you something, the box shows it with its options. Click one, tick several, or type your own answer; the answer goes straight back to the agent. Or choose **In terminal** to answer there.

- **Waiting for you** — what the agent said last, with a reply field. Click in it, type, press Enter (Shift+Enter for a new line), or click one of your quick replies to send it. The buttons under the field come from the message itself: the choices it lists, the things it says you can say, or yes and no. The add-ons ask agents to end a question with a few replies to choose from; you can turn that off in Settings > Quick Replies. A dashed one is the agent's own guess at your next message (Claude Code and OMP make it anyway, so it costs nothing extra); press Tab to edit it first. To add pictures, paste them, drop them on the box, or click the picture button. Click any picture to pop it out bigger. Scroll to zoom, drag to move around, and click outside it or press Esc to put it back. **OK** just closes the box. If a reply can't be delivered, the box stays open with your text and says so.

![Replying to Claude from the box](docs/images/reply.webp)

The box appears wherever your mouse is, clamped to stay fully on one monitor. Drag it by its top bar to move it; a box you've moved doesn't close itself when your mouse leaves. If the agent stops waiting (you cancelled it, or answered in the terminal), the box goes away by itself.

![The question nudge, and the "waiting for you" box with its pause-media button](docs/images/question-and-waiting.webp)

---

## Configuration

Risk patterns are editable. Create (optional):

```
%APPDATA%\mouse-alerts\config.toml
```

If the file is absent, the built-in defaults apply. Providing a list **replaces** that one category's default; omitted categories keep their defaults.

| Key | Flags | Default values |
|---|---|---|
| `destructive_patterns` | Destructive file ops | `rm `, `rmdir`, `rd `, `del `, `erase `, `ri `, `remove-item`, `clear-content`, `truncate`, `shred `, `-delete `, `format-volume`, `mkfs`, `dd if=` |
| `git_patterns` | Risky git/remote | `push --force`, `push -f`, `reset --hard`, `git clean`, `branch -d`, `push --delete`, `tag -d` |
| `system_patterns` | Installs / network / system | package installs (npm, pnpm, yarn, bun, pip, uv, cargo, winget, choco, scoop), downloads (`curl `, `wget `, `iwr `, `irm `), `iex `, `sudo `, registry and service changes |
| `secret_patterns` | Credential / secret paths | `.env`, `.credentials`, `id_rsa`, `.pem`, `.key`, `secrets` |
| `path_tools` | Tools whose target is a path (checked for writes outside the project) | `Write`, `Edit`, `NotebookEdit` |
| `suppress_in_vscode` | If `true`, stay silent (defer to the terminal) while that project's VS Code window, or that OMP session's terminal tab, is focused | `false` (always show the box) |
| `subagent_alerts` | If `true`, permission requests from sub-agents pop a box too. If `false` they wait in the terminal, so a helper can sit there blocked without telling you | `false` |
| `codex_cloud_enabled` | Poll signed-in Codex Cloud tasks for attention-worthy changes | `false` |

Matching ignores case. A pattern that starts with a letter must start a word (`rm ` doesn't match `docker run --rm `), and one that starts with a dot must be a whole file extension (`.key` doesn't match `Object.keys`).

Git commands are also read properly, so `git push origin main --force`, `git push origin +main` or `git checkout -- .` turn red wherever the flag is. Set `git_patterns = []` to switch the git checks off altogether.

This is a warning light, not a sandbox: a command can be written so that no pattern sees it. Read before you approve.

Example:

```toml
# %APPDATA%\mouse-alerts\config.toml
git_patterns = ["push --force", "push -f", "reset --hard", "filter-branch"]
# other categories keep their defaults
```

### Settings panel

Appearance and behavior are edited live from the **tray panel** (left-click the tray icon); changes persist to the same `config.toml`:

- **Appearance** — theme, text size, reduce motion.
- **Attention** — alert sound on/off, and only-when-away.
- **Media** — *Pause media on alert* (default on), *Exit fullscreen on alert* (default off), and *Game mode* (suppresses both while you game). These fire only when you click **OK** on a *waiting* or *question* alert — tool approvals are unaffected.
- **General** — launch at login, and a shortcut to the advanced config file.

---

## Project structure

A Cargo workspace plus a Tauri app:

```
crates/
  protocol/    wire types + named-pipe framing (shared)
  classify/    risk classifier + TOML config
  foreground/  "is the right VS Code window focused?" suppression
  hook/        the mouse-alerts-hook binary Claude Code or Codex runs
  server/      request handler + named-pipe accept loop (the daemon's brain)
claude-mod/    the Claude Code plugin that carries your replies back
omp-extension/ the OMP extension: alerts, questions, approvals and replies
app/           Tauri v2 tray daemon — the visible box (Rust + vanilla TS + CSS)
docs/          INSTALL.md, TROUBLESHOOTING.md, and the design spec + plan
```

The headless crates are fully unit-tested; the box UI is tested with Vitest.

---

## Disable / uninstall

- **Pause it:** remove the integration in **General**, disable **Watch Codex Cloud**, and/or right-click the tray icon → **Quit**.
- **Stop autostart:** turn off **General → Launch at login**.
- **Uninstall:** first remove the Claude Code, OMP and Codex integrations in **General**, or the agents will keep calling a program that is gone. Then uninstall it from Windows Settings.

If the daemon isn't running, approvals safely fall back to the normal terminal prompt.

---

## Development

```sh
cargo test                 # all Rust crates
cd app && npm test         # the box UI (Vitest)
cd app && npm run tauri dev # run the daemon in dev mode (tray app)
```

Design docs: [spec](docs/superpowers/specs/2026-06-25-mouse-alerts-design.md) · [implementation plan](docs/superpowers/plans/2026-06-25-mouse-alerts.md).

See **[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)** if something isn't working.

## License

[MIT](LICENSE)
