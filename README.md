# Mouse Alerts

**When your coding agent needs you, the question pops up at your mouse, even over fullscreen video. For Claude Code, [OMP](https://github.com/can1357/oh-my-pi) and Codex on Windows 11.**

I let an agent work on one monitor and watch something on the other. Then I'd look over and find it had been waiting ten minutes for a yes. So now the question comes to me: approve it, answer it or write back, and never leave the video.

**[Download](https://github.com/sagerobot/Mouse-Alerts/releases/latest)** · **[Try it on the page](https://sagerobot.onrender.com/practical/mouse-alerts/)** (the real alerts, in your browser)

![A curve for each chat at the edge of the screen, one agent telling what it did, and an approval alert, all over a movie](docs/images/overview.webp)

---

## What it does

| | Claude Code | OMP | Codex | OpenCode | Antigravity |
|---|---|---|---|---|---|
| Approve or deny at your mouse | Yes | Yes | Yes | In chats started here* | In chats started here |
| Tells you when it's done | Yes | Yes | Yes | In chats started here | In chats started here |
| Answer its questions in the alert | Yes | Yes | In chats started here | As buttons under its message | As buttons under its message |
| Reply from the alert | Yes | Yes | In chats started here | In chats started here | In chats started here |
| Bubbles and chat at the edge | Yes | Yes | In chats started here | In chats started here | In chats started here |
| Run it without a terminal | Yes | Yes | Yes | Yes | Yes |

*OpenCode only asks when its own settings say so. By default it just goes ahead.

### Approve at your mouse

![A normal approval and a dangerous one](docs/images/approvals.webp)

- **Normal actions** get one line with **Approve** and **Deny**. A change to a file shows what goes and what comes, and a plan is there in full.
- **Dangerous ones turn red**, show the whole command, and put **Deny** under your mouse, so a quick click does no harm. Approve waits a moment, until you have moved the mouse, and until a long command was scrolled to its end. That covers deleting files, databases or things in the cloud, rewriting git history, installing or publishing things, changing the system, and touching secrets or files outside the project. You can edit all four lists. Characters you couldn't see are shown, and turn an alert red too.
- **Say why** below Deny sends the agent your reason along with the no, so it can go on the right way at once.
- **Approve for this session** stops the same question for the rest of that chat. It says exactly what it allows, saves nothing for later, and isn't offered on a red alert.
- **No mouse needed:** while an alert is up, **Ctrl+Alt+Enter** goes to it from any program. Then Enter presses the marked button (Approve, or Deny on a red one), Tab goes to the next one, and Esc closes the alert. Afterwards you are back where you were. Change the shortcut under Settings > Alerts and sound.
- **Connected tools can ask you something too:** a form to fill in, or a page to open to sign in.
- **Your click answers the alert you clicked.** An alert ignores clicks for a moment after it appears, and the second half of a double-click can't approve the next request.
- **It never approves anything by itself.** If the app isn't running or something breaks, the normal terminal prompt takes over.
- **One alert at a time**, approvals first. Sub-agents don't pop up alerts: one that needs your OK shows on its agent's bubble, and you answer it in the chat. An agent that finishes ten turns while you're away leaves one notice, not ten.

### Answer from the alert

![Replying from the alert](docs/images/reply.webp)

- **Reply** when an agent is done: the alert shows what it said, with a field to answer in and one-click replies. You can attach pictures. Links, folders and files in it open as in the chat.
- **Questions with options** show their options, and the pictures that go with them. Pick one, tick several, or type your own answer. When a message lists three or more choices, **Pick several** sends them together.
- **Cards to swipe**: an OMP agent with many yes-or-no questions can bring a stack of cards. Drag one to the right for yes or to the left for no, skip it, or add a note. You can look over all of them before you send.
- **Going back to the terminal?** Click **OK** and it can pause your video on the way, and drop it out of fullscreen if you turn that on. **Game mode** switches both off.
- **Quiet when you need it:** for half an hour, an hour or until the morning (settings, or right-click the tray icon), every day at the times you choose, during a PowerPoint slide show, and with **Game mode** in anything full screen except a video. Bubbles still show who needs you. What waits for your answer comes up when it's over. While the PC is locked, alerts wait for you.

### All your agents at the edge

![One agent's whole chat, opened from its bubble](docs/images/chat.webp)

- **Push the mouse to the left edge** and a bubble slides out for each session: working, needs you, finished or stopped. The rest of the time nothing shows, except a small curve for each chat that has something for you, each in its own color; the bubble has a ring of the same color. When an agent says something, its bubble comes out of its curve and goes back into it. A chat that only said something breathes slowly. One that finished is bigger, one that needs you bigger still, and if you left its alert it breathes more often and sends out a ripple. Bring the mouse near and the closest one reaches out to it, to show how many messages wait and whether the agent needs you (!) or is finished (✓). Click it to open that chat. How the curves move, their shape, their size and how strongly the mouse pulls are in the settings under **Bubbles and chat**, with a sample to try.
- **Point at a bubble** for a preview of what it is doing right now. The half by the screen edge shows its to-do list and what each helper is up to; the other half shows its messages. Hold **Shift** for both. In the settings you choose what each half shows: the to-do list, new messages, the chat so far, or everything. The halves can be left and right, wherever the bubbles are, or you can turn them off: then the whole bubble shows one thing, and the other while you hold Shift.
- **Only your own chats** get a bubble and call you. When an agent runs Codex, Claude or another agent as a command, that one counts as its helper: it finishes quietly, and if it needs your OK, that shows on the bubble of the agent that runs it.
- **The line above the message field** in the chat shows how far the agent is and who is helping. Click it for the whole plan, and for each helper its task, its current step and what it reported.
- **Click it** for the whole conversation, and write to it, even while it is working. Press Enter to send, and it tucks itself away once your mouse leaves, or pin it to keep it open. Drag its edges to resize it. Open a step to see the exact command, its output, or the lines it changed. Click a link to open it in your browser, or a folder or file on your PC to see it in Explorer; right-click it to copy it.
- **Approve and answer right there.** While the bubbles or the chat are out, no alert pops up at your mouse. An arrow points at the bubble that needs you instead. If you leave without looking at it, the alert comes after a few seconds.
- **Right-click it**, whether the chat is open or not, for a quick message without going to that chat, to give that chat a name and a color, or to end the session or remove its bubble. A removed bubble comes back when that agent needs you, or when you open it from the earlier chats.
- **What you haven't sent** stays with its chat, also after a restart or an update.
- **Resume with another model:** open **Choose model** or **Resume with a model** in an inactive chat. If the program only lists models while running, you can resume without sending a message and then switch.
- **The pencil** beside the name of an open chat changes its name, its color and its badge, the small icon in the corner of its bubble. Besides many emojis there are icons for jobs, like builder, tester or writer. The large picture is the same for all chats of a project: you change it one step further, and see it on all its bubbles first.
- **My PC** is an agent without a project, always first in the row. Its bubble opens the chat that is going on, or an empty page for a new one with your earlier chats below; **+ New chat** starts over at any time. Click **Model** below the message box to pick from the models you have in OMP, even before sending your first message. My PC remembers the choice for its new and resumed chats without changing other agents. Tell it "start a new project where we do …": you see a card with the name, the folder and the task, and after **Start** an agent begins there. Ask it anything, have it find a file, look into your other chats or pass one of them a message. It can open a new chat in any of your projects, and knows how Mouse Alerts works. It may look at everything, but asks before it changes, runs or sends anything. It keeps a small notes file about how you like things. Needs OMP; you can take it out in the settings under **Bubbles and chat**.
- **Several agents in one project** lie on top of each other in one spot. Point at it and they spread out, and the other bubbles make room. Each then has its own icon large, or two letters of what it is about, and the project's small in the corner. The one that leads keeps the project's; the settings have more choices for that, and can put a name under each bubble. The small arrows under the bubbles keep every project spread out. The one that needs you is on top.
- **Catch me up:** with more than 10 unread messages in a chat, this button shows beside **Mark all read**. It asks the agent for a short summary of what you missed, and marks it all read.
- **Agents of one project write to each other** by themselves when their work touches, for example to pass on a job or to report. A message goes only to the one it is for, and wakes it if it sleeps. You find it in that agent's chat, with the name of who wrote it. You talk to each agent in its own chat, and after a number of messages without you they stop and ask. An agent that wants to change a file another one is still working on is told so first.
- **Right-click a text field** to paste into it, text or a picture.
- **A drawer for your project:** agents can make you buttons and controls beside the chat, to start your app, send a request you often make, or change a setting. A small arrow at the lower corner of the chat opens it. While it is empty, one click there asks your agent to fill it. **My PC** has one too, for your whole PC. Before a button runs something for the first time, you see the exact command and decide.
- **Its icon** is the project's own, one its agent puts in place when you ask, or one you choose with the pencil beside the name of a chat.
- **The cache timer** at the top of a chat counts down how long the AI still remembers it. After that your next message has the whole chat read again at full price, so the chat offers to start a fresh one. Click the timer to **warm it up now**, or tick **Keep warm** to have that done by itself while you're away. It pauses after about 11 hours without a message from you. Nothing of it shows in the chat, and it uses a little of your plan each time. It shows for Claude models, which say how long that is.
- **How much is used** of your AI plans shows in the top corner of the chat: every account OMP is logged in to, and Antigravity. Click it for every limit and when it starts over. It asks the `omp` and `agy` programs, so it needs those installed and logged in.
- **How busy your PC is** shows under that: processor, memory and graphics. Click it to see how much each project's agents are using.
- **Agents take turns with heavy work.** Builds, tests and renders of all your agents wait until there is room for them, so your PC stays usable. Quick checks still get through while long jobs run. Under the PC's meter you choose *Light*, *Normal* or *All out*, for good or for an hour, see what runs and what waits, and can stop a job or let it go first. The agent that leads a project may change the order of that project's own waiting jobs. When the PC is about to freeze, Mouse Alerts ends the biggest job of an agent and tells it so. Your own programs are never touched.
- **Nothing goes by unseen.** A number on the bubble counts the messages you haven't seen, and the chat opens at the first one. A message counts as seen once it has been on your screen long enough to read, or when you rest your mouse on it. Scrolling past it doesn't count.
- **What agents say as they work** pops up beside their bubble for a few seconds, starting with their answer to you. Point at a message to mark it as read, or at a bubble to list all you haven't seen. It doesn't take the keyboard, and clicks around it go to what is under it. You can turn the progress updates off under **Focus**.
- **A question stays open until you answer it.** Its reply buttons stay in the chat, also when the agent carries on with something else meanwhile.
- **Pause what you're watching** from the corner of the chat: it shows the logo of what is playing, like YouTube or Spotify, with a pause button.
- **The chat keeps the keyboard** when another program comes in front by itself, for example when an agent opens a page in your browser. It still goes away when you click somewhere else.
- **Diagrams** an agent describes in Mermaid or SVG are drawn, in messages and in questions.
- **Click a picture** in the chat to pop it out over the screen. The chat stays out behind it. Scroll to zoom, drag to move around.
- It works over fullscreen video and stays out of fullscreen games. Drag the small bar next to the bubbles to move them to another edge, or into a corner, where they fan out. You can turn them off in the settings.

![A quick message to one agent, with a name and a color for its chat](docs/images/quick-message.webp)

### OMP without a terminal

- **Click +** under the bubbles for your projects. Each has a page with its agents and their jobs, its drawer and its earlier chats. *Just a chat* there starts OMP, Claude Code, Codex, OpenCode or Antigravity without a job. Each needs its own program (`omp`, `claude`, `codex`, `opencode`, `agy`) installed and logged in once. When one isn't logged in, its chat has a button for that. OpenCode has to be a recent one (`opencode upgrade`), and only asks for approval if its own settings say so.
- **Lasting agents:** give one a name and a job, like *Shop: in charge of the shop*. It stays when a chat of it ends: the next one begins with its job and its notes, which you can read and change. **+ New chat** and **End session** have it bring those notes up to date first; you can type your next message meanwhile. **Lead**, **Planner**, **Bug fixer** and **Reviewer** are ready-made starts. **+ Add another** hires a whole team with one click. With nothing to do, its program ends by itself after an hour, and it wakes up when you write to it. Send it to rest and it waits on the page of its project, or let it go. They run in OMP, Claude Code, Codex, OpenCode or Antigravity: you choose.
- **One of them leads a project**, with a ★ on its bubble. Tell it everything that comes to mind, one thing after the other: it does small things with its own helpers, passes on what another agent looks after, and suggests a chat of its own for a big job, which you start with one click. That one reports back, and closes an hour after it is done. When the work moves on, **Make it the lead** on another agent (in its **⋯** menu or on the page of its project) has the old one write a handover. A lead can suggest that too; you decide.
- **What you asked for** is a list at the top of the lead's chat and on the page of the project: what is open, who has it and how far it is. The agents keep it, you can tick things off or take them out, and the next lead goes on with it.
- **Hire from a chat:** say "hire an agent for the shop" or "split this into three", or let the agent suggest it when something clearly needs its own. You see a small card with all of them, to change or leave out: **Hire**, or **Keep it in this chat**. The new one knows who created it and what that chat passed on, and they can write to each other.
- **They run in the background**, and the chat is all you need: you see what it says as it writes, stop it, change the model or how hard it thinks, and type `/` for its commands. Each is the program you installed, with your own login and settings. A Claude Code or OMP chat that you started in a terminal can move here, and back, in the **⋯** menu. Codex chats from a terminal don't show here.
- **The clock** next to it lists your earlier chats by folder, with a search through everything that was said in them. Clicking a result goes to that message. Read any of them, and go on where you left off.
- **⋯** in a chat ends it, restarts it, or moves it between the background and a terminal.
- **It keeps running** when Mouse Alerts restarts or updates. A question that was open is asked again.
- A few things still need a terminal, like logging in with a password.

### And

- **Mouse Alerts itself keeps everything on your PC.** No account, no tracking. The chat is read from files Claude Code and OMP already keep. Talking to an agent and having it read out is done on your PC too. The agents do send your chats to the AI company behind them, just as they do in a terminal. You log in to them yourself; Mouse Alerts never sees or keeps a login. It asks GitHub for a new version when it starts and twice a day.
- **It repairs itself.** If an alert fails to come up, the app rebuilds it within seconds, and hands the question to the terminal if it can't.
- **It starts with Windows** and sits in the tray.

---

## How it works

Mouse Alerts has two pieces. In Claude Code and Codex it uses the built-in
`PermissionRequest` hook (plus `Stop` for the waiting alert):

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
   • otherwise shows the alert at your cursor
   │
   ▼
You click Approve / Deny
   │
   ▼
The decision flows back through the hook to the agent
```

Your click **is** the decision — the terminal prompt does not also appear. The terminal only takes over in the two deliberate fallback cases: when the alert is suppressed (you're in that project's window) or when something is wrong (fail-safe).

For replies, the app also installs a small Claude Code plugin ([`claude-mod/`](claude-mod/hooks/register.js), under 100 lines). When a turn ends it waits for what you type in the alert and submits it to that session as your prompt. If you answer in the terminal instead, it closes the alert. Claude Code marks these prompts in the terminal as coming from the mouse-alerts plugin.

Pictures you attach are saved in `%APPDATA%\mouse-alerts\pictures` and deleted after a week. OMP gets the picture in your message. A Claude Code plugin can't do that, so Claude is told where the file is and opens it; the plugin lets it open those files without asking you.

OMP needs only one small extension ([`omp-extension/`](omp-extension/index.js)), which sends its alerts and carries your answers back. OMP's own prompt stays open as well; answer in either place.

---

## Install

1. Download the installer from the **[latest release](https://github.com/sagerobot/Mouse-Alerts/releases/latest)** and run it. It isn't signed, so Windows may show a warning: choose **More info → Run anyway**.
2. Start **Mouse Alerts** from the Start menu. It sits in the system tray and starts at login from then on.
3. The welcome window opens the first time. Set up your agents there, or later: left-click the tray icon → **General**, then set up the Claude Code, OMP and/or Codex integration. The app merges into `~/.claude/settings.json` and `~/.codex/hooks.json`, and keeps a backup of each. For Claude Code it also adds the reply plugin in `~/.claude/skills/mouse-alerts`. For OMP it adds an extension in `~/.omp/agent/extensions/mouse-alerts`.
4. Right-click the tray icon → **Test alert** to see one.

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

From 0.4.1 on, Mouse Alerts tells you when there is a new version: a dot on the ⚙ button. Click it, then **Install**. It takes a few seconds and your agents keep working. Nothing is installed without your click.

On 0.4.0 or older, do it by hand one last time: quit Mouse Alerts from the tray, then download and run the newest installer. A copy you built yourself doesn't update itself.

---

## Using it

Once installed, just use your agent normally. When it needs you:

- **Calm alert** — `Project · Bash: run the tests` with **Approve** / **Deny**. Glance, click.
- **Red alert** — a dangerous action; the full command and the reason(s) are shown, Deny is under your mouse, and Approve is held until you had a chance to read it.
- **Question** — when Claude Code or OMP asks you something, the alert shows it with its options. Click one, tick several, or type your own answer; the answer goes straight back to the agent. Or choose **In terminal** to answer there.

- **Waiting for you** — what the agent said last, with a reply field. Click in it, type, press Enter (Shift+Enter for a new line), or click one of your quick replies to send it. The buttons under the field come from the message itself: the choices it lists, the things it says you can say, or yes and no. The add-ons ask agents to end a question with a few replies to choose from; you can turn that off in Settings > Quick Replies. A dashed one is the agent's own guess at your next message (Claude Code and OMP make it anyway, so it costs nothing extra); press Tab to edit it first. To add pictures, paste them, drop them on the alert, or click the picture button. Click any picture to pop it out bigger. Scroll to zoom, drag to move around, and click outside it or press Esc to put it back. **OK** just closes the alert. If a reply can't be delivered, the alert stays open with your text and says so.

The alert appears wherever your mouse is, clamped to stay fully on one monitor. Drag it by its top bar to move it; an alert you've moved doesn't close itself when your mouse leaves. If the agent stops waiting (you cancelled it, or answered in the terminal), the alert goes away by itself.

![A question with its options](docs/images/question.webp)

---

## Configuration

Risk patterns are editable. Create (optional):

```
%APPDATA%\mouse-alerts\config.toml
```

If the file is absent, the built-in defaults apply. Providing a list **replaces** that one category's default; omitted categories keep their defaults.

| Key | Flags | Default values |
|---|---|---|
| `destructive_patterns` | Deleting or overwriting | `rm `, `rmdir`, `rd `, `del `, `erase `, `ri `, `remove-item`, `clear-content`, `truncate`, `shred `, `-delete `, `format-volume`, `mkfs`, `dd if=`, `rimraf`, `shutil.rmtree`, formatting a drive, `drop table`, `drop database`, `drop schema`, `delete from ` |
| `git_patterns` | Risky git/remote | `push --force`, `push -f`, `reset --hard`, `git clean`, `branch -d`, `push --delete`, `tag -d` |
| `system_patterns` | Installs / network / system | package installs (npm, pnpm, yarn, bun, pip, uv, cargo, winget, choco, scoop), downloads (`curl `, `wget `, `iwr `, `irm `), `iex `, `sudo `, registry and service changes, publishing (`npm publish`, `cargo publish`, `docker push`, …), `ssh `, `scp `, `s3 sync`, `s3 cp`, `-encodedcommand` |
| `secret_patterns` | Credential / secret paths | `.env`, `.credentials`, `id_rsa`, `.pem`, `.key`, `secrets` |
| `path_tools` | Tools whose target is a path (checked for writes outside the project) | `Write`, `Edit`, `NotebookEdit` |
| `suppress_in_vscode` | If `true`, stay silent (defer to the terminal) while that project's VS Code window, or that OMP session's terminal tab, is focused | `false` (always show the alert) |
| `subagent_alerts` | If `true`, permission requests from sub-agents pop an alert too. If `false` they show on the bubble of their agent and in its chat, where you can answer them, as well as in the terminal | `false` |
| `codex_cloud_enabled` | Poll signed-in Codex Cloud tasks for attention-worthy changes | `false` |

Matching ignores case. A pattern that starts with a letter must start a word (`rm ` doesn't match `docker run --rm `), and one that starts with a dot must be a whole file extension (`.key` doesn't match `Object.keys`).

Git commands are also read properly, so `git push origin main --force`, `git push origin +main` or `git checkout -- .` turn red wherever the flag is. Set `git_patterns = []` to switch the git checks off altogether.

The same goes for deleting with cloud and server tools (`kubectl -n prod delete …`, `terraform destroy`, `gh repo delete`) and for connected tools with a name like `delete_repository`; `destructive_patterns = []` switches those off. Installing just what the project already lists (`npm install`) and asking a server on your own PC (`curl http://localhost:3000`) stay calm.

This is a warning light, not a sandbox: a command can be written so that no pattern sees it. Read before you approve.

Example:

```toml
# %APPDATA%\mouse-alerts\config.toml
git_patterns = ["push --force", "push -f", "reset --hard", "filter-branch"]
# other categories keep their defaults
```

### Settings

Click the tray icon, or the gear under the bubbles. Changes apply right away and are saved in the same `config.toml`. The first page has the switches for alerts, sound, game mode, the bubbles, and staying hidden while you're in the agent's window. Under it:

- **Appearance**: eight themes for every window, each with its own bubble shape; text size, less motion. *Classic* is the look from before 0.3.
- **Bubbles and chat**: what pops up beside a bubble, and what its preview shows.
- **Alerts and sound**: when the alert shows, *Quiet times*, *Close them when I move on* (after 5 seconds with the mouse elsewhere; off), the chime, and *Pause what's playing* (on) and *Leave fullscreen* (off). Those two only happen when you click **OK** on a *waiting* or *question* alert, and never in game mode.
- **Quick replies**: your own replies, for under what an agent said.
- **Voice**: the microphone and reading aloud, with a choice of voices. Needs OMP.
- **Agents**: connect Claude Code, OMP and Codex.
- **Sharing the PC**: whether agents take turns, how many jobs and games at most, going easy on battery, and the safety net.
- **General**: start with Windows, updates, and the settings file.

---

## Project structure

A Cargo workspace plus a Tauri app:

```
crates/
  protocol/    wire types + named-pipe framing (shared)
  classify/    risk classifier + TOML config
  foreground/  "is the right VS Code window focused?" suppression
  turns/       whose heavy job may run now, and when the PC is about to freeze
  transcript/  reads the chats the agents keep, for the bubbles and the chat
  hook/        the mouse-alerts-hook binary Claude Code or Codex runs
  server/      request handler + named-pipe accept loop (the daemon's brain)
claude-mod/    the Claude Code plugin that carries your replies back
omp-extension/ the OMP extension: alerts, questions, approvals and replies
app/           Tauri v2 tray daemon — the visible alert (Rust + vanilla TS + CSS)
docs/          INSTALL.md, TROUBLESHOOTING.md, and the design spec + plan
```

The headless crates are fully unit-tested; the alert UI is tested with Vitest.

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
cd app && npm test         # the alert UI (Vitest)
cd app && npm run tauri dev # run the daemon in dev mode (tray app)
```

Design docs: [spec](docs/superpowers/specs/2026-06-25-mouse-alerts-design.md) · [implementation plan](docs/superpowers/plans/2026-06-25-mouse-alerts.md).

See **[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)** if something isn't working.

## Not affiliated

Mouse Alerts is an independent project. It isn't made, endorsed or supported by Anthropic, OpenAI, Google, OpenCode or OMP. It runs the programs you installed, unchanged, on your own accounts, so their terms and limits apply. The names belong to their owners.

## License

[MIT](LICENSE)
