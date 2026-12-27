# CLAUDE.md

Operational reference for working on **Mouse Alerts** — a Windows 11 system-tray
daemon (Tauri v2: Rust + WebView2 + TypeScript) that replaces Claude Code and Codex
terminal approval prompt with a box at the mouse cursor, even over fullscreen
video. User-facing overview lives in `README.md`; this file is the build/deploy
and behavior reference for an agent working in the repo.

## Architecture

**Names.** What the user reads says *alert* (the pop-up at the mouse), *bubbles* (at the screen edge), *preview* (what
pointing at one shows) and *chat* (its window). The code calls the first three box, dock and card.

Cargo workspace + a Tauri app. One alert is shown at a time (`server::queue::AlertQueue`:
approvals and questions go ahead of notifications and take the box over from one; at most one
notification per agent session, or per project when the session is unknown). The daemon never auto-decides — on any failure it falls back to the
terminal prompt. Every alert has an id that the box page sends back with each click
(`submit_decision`), so a click can only answer the alert it was made on; keep it that way.

- `crates/protocol` — wire types + named-pipe framing. Pipe `\\.\pipe\mouse-alerts`;
  each frame is a 4-byte little-endian length + JSON. One request → one response
  per connection.
- `crates/classify` — risk classifier **and** the `Config` settings struct
  (serialized to `config.toml`).
- `crates/foreground` — Win32/WinRT helpers: foreground window + handle, fullscreen
  detection (`rect_is_fullscreen`/`is_fullscreen`), `exit_fullscreen`
  (SetForegroundWindow + Esc), SMTC media pause (`pause_active_media` +
  `is_spotify_app_id`), and the "matching VS Code window?" suppression logic. Pure
  predicates are always compiled & unit-tested; the Win32/WinRT glue is `#[cfg(windows)]`.
- `crates/turns` — who may start a heavy job, and when to step in before the PC freezes (see "Sharing the PC"). Pure logic.
- `crates/transcript` — reads OMP's and Claude Code's session files: the conversation, current step, to-do
  list and sub-agents.
- `crates/server` — named-pipe accept loop + `handle_request` (the daemon's brain), the alert queue, and
  `roster.rs` (which agents are running and what each is doing).
- `crates/hook` — `mouse-alerts-hook.exe`, the binary Claude Code or Codex runs; reads the
  hook JSON on stdin and sends a `Request` over the pipe.
- `claude-mod/` — the Claude Code mod that carries replies back (see "Replying from the box");
  embedded in the daemon and installed by `addon.rs`.
- `omp-extension/` — the OMP extension (see "OMP"); embedded and installed the same way.
- `app/src-tauri` — the tray daemon: `presenter.rs` (shows the box, `engage_alert`),
  `settings_window.rs` (settings commands + `AppState`), `lib.rs` (setup/tray/pipe spawn).
- `app/src-tauri/src/host.rs` + `omp.rs` — OMP without a terminal (see "OMP in the background").
- `app/src` — frontend (vanilla TS + CSS): `render.ts` (the box), `settings*.ts`
  (the settings, a view of the chat window), `voice.ts` (see "Voice"), tested with Vitest.

Flow: agent hook → `mouse-alerts-hook.exe` → pipe → daemon `present()` → box at cursor →
user clicks → decision back through the pipe → hook → agent.

**Frosted glass** (Glass theme): `frost.ts` tells `foreground::frost` where the alert, the chat and its drawer are, and Windows blurs what is
behind them, in the same window. The page only gets clearer (`data-frost`) when that worked: with "Transparency effects" off it stays dense.
The ready-made acrylic is no use here: it fills the whole rectangle of a window.

## When it is quiet

`quiet.rs`: `why` says why no alert may come up now: muted (`paused` until a restart, `muted_until`), quiet hours, the PC is locked, a slide show,
or a full-screen program in game mode (`is_game_like`). `in_box` asks it before each showing. An approval or question is parked on its bubble and
comes up when it is over; one without a bubble goes to its terminal. A notification is dropped, for its bubble tells, except when the user was
away: then it waits. Neither do messages pop up beside the bubbles. What the user asks for themselves (`asked_for`) always comes.

## Build / deploy — IMPORTANT

The daily daemon runs from the **optimized release** binary
`target/release/app.exe`, autostarted at login (HKCU `...\Run` value
"Mouse Alerts"). It runs from the repo's `target/release`, so the repo must stay
put (a `cargo clean` or moving the folder breaks autostart — rebuild/relaunch to
re-register).

**Rebuild the daemon with the Tauri CLI, never plain `cargo`:**

```sh
cd app && npx tauri build --no-bundle      # or: npm run tauri build -- --no-bundle
```

- **Do NOT use `cargo build --release`** for the app. It produces a *dev-mode*
  binary that loads the frontend from the Vite dev server (`localhost:1420`)
  instead of the embedded assets, so the panel/box show a blank
  *"Hmmm… can't reach this page / localhost refused to connect"* page. Only the
  Tauri CLI embeds the prod assets. (Tell-tale: the CLI recompiles the `app`
  crate even right after a `cargo build --release`, because it sets a different
  build cfg.)
- **Stop the running daemon before building** — it locks `target/release/app.exe`
  (otherwise the link step fails with `Access is denied (os error 5)`):
  `Get-Process app | Stop-Process -Force` (PowerShell).
- **Relaunch:** `Start-Process "target\release\app.exe"` — on startup it
  re-registers autostart to its own path and claims the named pipe.
- The **hook** binary is a normal (non-Tauri) crate, so plain cargo is fine:
  `cargo build --release -p hook` → `target/release/mouse-alerts-hook.exe`.
- **Release vs dev build:** what others install comes from `scripts/build-release.ps1`, which turns the `updater` feature on, signs, and
  makes `latest.json`; see `docs/RELEASING.md`. The everyday rebuild stays `npx tauri build --no-bundle` (feature off: never self-updates).

## Tests

```sh
cargo test                       # all Rust crates (from repo root)
cd app && npx vitest run         # frontend (or: npm test)
cd app && npx tsc --noEmit       # typecheck
```

Win32 input synthesis and the real pause / exit-fullscreen behavior cannot be
unit-tested — verify by running the app (see "Testing alerts manually").

## Claude Code and Codex hook integration

Configured in the **user's global** `~/.claude/settings.json` (per-machine, NOT in
this repo), under `hooks`:

- `PermissionRequest`, matcher `"*"` → `mouse-alerts-hook.exe`: every tool that needs a yes, also plans (`ExitPlanMode`), web
  searches and connected tools. A yes to a plan has to hand its whole input back as `updatedInput`.
- `StopFailure` (stopped with an error or at a limit) and `Elicitation` (a connected tool asks something). Only with Claude Code
  2.1.101 or newer: an older one ignores the whole settings file when it has a hook it doesn't know.
- `PreToolUse` (`Bash|PowerShell`), `SessionStart`, `SubagentStart` → the same exe, see "Sharing the PC". `refresh_hooks`
  adds them at startup for programs that were connected before.
- `Stop` → `mouse-alerts-hook.exe` (the "Claude is waiting" nudge — fires at the
  end of every turn).

Hook config changes apply to **new/resumed** Claude Code sessions only.

**Forms of connected tools** (MCP elicitation) come from the hook, Claude Code, Codex and ACP alike: `protocol::form::Form` turns them into
questions, or an approval with "Open the page", and the answers back into what MCP wants. What changes in a file is
`protocol::change::diff`, in `Request.diff`; the pages color it with `diffLines`.

Codex is registered separately in `~/.codex/hooks.json` by the General settings page. Its
command is shell-form with a quoted executable plus `--provider codex`; do not add Claude's
`args: []` field to this handler. Codex CLI and VS Code share this config. After setup/relink,
restart Codex and review the non-managed hook through `/hooks` once.

`app/src-tauri/src/cloud_watch.rs` contains the optional Codex Cloud adapter. It polls
`codex cloud list --json --limit 20` every 30 seconds only when `codex_cloud_enabled = true`,
seeds the first result without alerts, persists task states for deduplication, and sends
terminal/input/failure transitions through the normal presenter. Keep all experimental CLI
schema parsing isolated in that module.

## Alert kinds & the pause / exit-fullscreen feature

Three `RequestKind`s: **Approval** (Approve/Deny in the box), **Question**
(`AskUserQuestion`), **Notification** (the Stop-hook "Claude is waiting").

**Answering questions:** `app/src/question.ts` renders `Request.questions` (pick-one, pick-many, typed)
and `submit_answers` returns one string per question in `Response.answers`. For Claude Code the hook
turns those into an `allow` with `updatedInput.answers`, so the terminal never asks. Claude Code shows
its own prompt at the same time and doesn't stop the hook when you answer there, so the mod's
`tool.call` hook runs `--prompted` once the question is over. Approvals answered in the terminal have
the same problem; there the session's next status closes the box (see "The dock").

**Red alerts** (`careful.ts`, for the box and the chat): Deny is under the mouse, and Approve waits a second, for the mouse to really move
and for a long command to be scrolled to its end. Characters nobody would see are shown as `U+202E`, and are a reason for red (`is_hidden`).
A default list in `classify` that changes needs its old version in `upgrade_unedited`, since every list is saved in `config.toml`.

**More than yes or no** goes in `Response.answers`: `SESSION` with a yes, the user's reason with a no (`Response::reason`, `why.ts`). Only offered
where it arrives: `Request.takes_reason`, `for_session`. Claude Code takes the reason in its hook's `message` and a yes for the session as
`updatedPermissions` (`protocol::permission`, always `destination: session`); Codex's hook takes the reason, and refuses permissions. The others
get the reason as a message right after (`why_not` in `omp.rs`, and the OMP extension).

**Keyboard** (`keys.rs`, `keys.ts`): the shortcut is only registered while an alert is up, and only goes to it; it never answers. It acts on
release, and Esc only counts once the user went in, since a new window can get the keyboard by accident.

**Cards:** OMP's `<booldeck>` arrives as questions with `card` set; when all are cards, `deck.ts` shows them as a stack to swipe. The
answer to each is the label of its side, or `skipped`, with the user's note behind it.

**Background-task suppression:** a **Notification** is silently dropped when Claude only
paused to wait on a background task — the hook reads the `Stop` payload's `background_tasks`
array (Claude Code ≥ 2.1.145) and sets `Request.has_background_tasks`; the daemon suppresses
via `server::suppress_notification` when `classify::Config.suppress_on_background_tasks`
(default `true`, toggled in the settings) is on. Only Notifications
are affected (Approval/Question never carry the flag); older Claude Code omits the field, so
it degrades to always-notify. This is why a `Stop` notification can legitimately show no box.

**What an agent runs for itself**, like a `codex exec` or a `claude` in its shell, is its helper, not a chat: `dock::who_runs` finds the
agent among the processes above it (`foreground::hook_started_by`, up to a terminal window: what runs in there is the user's). It gets no
bubble, its "finished" is dropped, and an approval goes the way of a sub-agent's below. `codex exec` and `claude -p` are never news (`is_one_shot`).

**Sub-agents:** a hook payload raised inside a sub-agent carries `agent_id`. Those requests get no box
(`server::suppress_subagent`) unless `Config.subagent_alerts` (default `false`) is on. They go to `present_quietly`: listed
in the dock from the start as if the box had been left, with the name of the `helper`, so its agent's bubble needs the user and
the chat takes the answer. The `PermissionRequest` hook may wait a day for that (`APPROVAL_TIMEOUT`). **For a sub-agent in the
background Claude Code shows no prompt of its own until our hook is done**, so `dock::at_terminal` lets go once the user is busy at
a terminal; from then on it is only shown (`inTerminal`), until the session's "waiting" status ends. OMP's sub-agents never ask: OMP refuses instead. A sub-agent *finishing* fires
`SubagentStop`, which we don't register. While sub-agents run, the main agent's own `Stop` lists them
in `background_tasks`, so the suppression above covers it.

## Replying from the box (Claude Code)

The `Stop` hook still raises the alert and still never waits. The mod only carries the answer:

1. `session.start` sets `MOUSE_ALERTS_REPLY=2` (`1`: an older mod, no pictures); the hook exe inherits it and sends `can_reply`
   (not for `claude -p`, which never takes another prompt, and is left alone like `codex exec`: `is_one_shot`).
2. `turn.complete` (main agent, not aborted) runs `mouse-alerts-hook.exe --await-reply <session>`,
   which holds a pipe connection until that session's alert ends. `server::reply::ReplyDesk` matches
   the two by session id. The daemon answers `again` after 540 s because `$.process.run` stops at 600.
3. The box's `submit_reply` hands the text over; the mod calls
   `$.prompt.submit({ text, asUser: true })`. An undelivered reply keeps the box open with the text.
4. `prompt.submit` runs `--prompted <session>`, which withdraws an alert or question that is out of date.

Don't move this to the Stop hook: a hook's output reaches Claude as "not user input", and a Stop
hook that waits freezes the terminal. Don't use the mod API's `consent` either; that is only for
presses on the plugin's own UI. While the reply field is in use (`set_drafting`) nothing closes the
box, and an approval only takes it over once the user has left the field; the draft comes back.

After editing `claude-mod/`: `claude plugin validate claude-mod`. The daemon refreshes an installed
copy at startup.

**Pictures:** the page shrinks each one (`picture.ts`), `save_picture` stores it in
`%APPDATA%\mouse-alerts\pictures` (kept 7 days), and the reply carries the paths. A mod can't attach
an image to a prompt, so Claude is told the path, and a `tool.check` hook allows `Read` for exactly
those files. OMP gets them as image content. For a session whose add-on is older (`can_attach` unset)
the paths go in the text instead. The box window has `dragDropEnabled: false`, or Tauri swallows drops before the page.

**Headline and answers:** `gist.ts` reads both from the message (no AI): the first sentence, and the
choices, quoted replies or question at its end. The user's own quick-reply phrases win over ours.
`CHOICES_RULE` (`addon.rs`, setting `agent_choices`) asks agents to end that way. The app writes it into
the installed add-ons; it reaches the model once per conversation, never through the system prompt,
so the prompt cache stays intact.
The agent's guess at the next message arrives a moment later as `ModMessage::Guessed`: Claude Code's
`prompt.suggest` hook, and for OMP a read of `composer_prediction_offers` in its `history.db`
(undocumented; it fails quietly). It goes above the other answers so they don't move.

**Links in the chat and the box:** web addresses also in code and output (`withLinks`), and files and folders that are there (`places.rs`; from the
chat's folder in inline code). Those only ever show in Explorer: never open the file, an agent named it. `link-menu.ts` is the right-click menu.

**Message formatting:** `markdown.ts` builds elements from `marked`'s tokens. Never put agent text in
`innerHTML`: this page can approve commands. Pictures in a message load through `load_picture`: files
on this PC's drives only. Web ones are links, since fetching one would let agent text phone home.
Drawings (`mermaid` and `svg` blocks, `<pre class="mermaid">` in a question) are only ever an `<img>`. `diagram.ts` has Mermaid draw them in a
sandboxed frame without network, which can't reach this page; keep the engine out of the page itself.
`viewer.rs` + `viewer.ts` pop a picture out of the box: a clear window over the monitor's work area,
created once a chat shows a picture and then hidden, on which the picture animates from where it was clicked. While
it is open nothing takes the box away (`viewing`); it closes when it loses focus.

## The dock

`dock.rs` + `dock.ts`: a bubble at the screen edge for each agent (working, needs you, finished, stopped).
It is a window that never takes focus, made when the first agent shows up and hidden when there are none or
a full-screen window covers its monitor, except one of a browser or player (`is_video_app`). Tucked away it is 4 px wide and invisible (wider with the
swells, see below), and widens before the bubbles slide out: a wider one would
swallow clicks meant for what is under it. Nothing else in it moves on its own except the ring of one that works, while the bubbles are out, to keep it
free. Finished turns still pop a box; the user wants to be told.

- **The swells** (`swell.ts`): tucked away, the edge swells for each chat with something for the user, right where its bubble comes out, in a color the chat
  keeps (its bubble has a ring of it). `levelOf` says how much it matters: said something, finished, needs the user, and more
  when they left its box (`dock::ignored`, from `Outcome::Deferred`). That sets its size and how often it breathes. The mouse
  pulls them out from 170 px away, one and a little of those beside it (`pulls`), and that one shows its count and a mark.
  Each theme draws them its own way (`LOOKS` in `swell.ts`; `--tone` in `theme.css` is how strong the colors of chats are). They are drawn on a canvas, only while something moves, and breaths at 25 frames a second: CSS animations of the same
  cost a whole processor core. For this the window is 100 px wide while there are swells, but only a strip at the edge and the one pulled out (`grip`; a click opens
  its chat) take the mouse;
  `dock_clicks` lets the rest through and tells the page where the mouse is (`ma://near`). While a message pops up, only the
  swell of its agent gives way. A bubble always grows out of the tip of its swell and goes back into it (`toSwells` in `dock.ts`): it starts as
  a drop of the same color, inside it. `Config.curves` holds how they look and move;
  the settings page draws a sample with the same code (`isSample`).
- **Name and color** (`looks.rs`, `look-picker.ts`): the user's own for one chat, by session, in `looks.json`. The agent's title stays
  what it was; the page shows `name` and `tint` instead where they are set.
- **What agents do** comes from `ModMessage::Status`: Claude Code's `session.state` / `session.end` hooks
  (`mouse-alerts-hook.exe --status`), and the OMP extension's `report`. `at` orders them, since each has its
  own connection. "Finished" comes from the notification itself. Codex tells us nothing, so it isn't listed.
- **Gone:** a session is dropped when it says so or when its process (`pid` + start time) is. The list
  survives a restart of the daemon in `agents.json`, without what agents said.
- **Clicking** (`dock_open`) opens the chat, which shows what the agent asks (`ask.ts`). `chat_answer` answers
  it by alert id; `presenter::alert` races that against the box. An approval or question that left the box
  unanswered is parked there rather than answered with Ask (the agents show their own prompt meanwhile). A
  session without a file gets its parked alert back in the box (`AlertQueue::prefer`), or else its terminal.
- **No box while the bubbles or the chat are out** (`dock::is_open`): the bubble calls instead (`calling` in
  `dock-ui.ts`). `in_box` holds the alert until they have been away for `SNOOZE`, and drops a notification
  that was dealt with by then.
- **Hidden** (`dock_hide`): the session stays in the roster, only its bubble goes. Asking something or
  opening its chat brings it back.
- **Ending** (`session_end`): a background one through its host; an OMP one gets `end` on its listening line;
  what is left after that is killed by pid, if that process still is the same one.
- **Icons** (`icons.rs`): the user's choice (`icons` in the config, by git root), else `.mouse-alerts/icon.*`, which
  `drawer-guide.md` tells agents to put there and `watch` notices, else the icon file nearest the project's root, else the emoji of the title or initials.
  That is one picture for the whole project. The badge in the corner is of one chat (`badge` in `looks.rs`) or the icon of a lasting agent. Our own
  badges (`badges.ts`) are kept as an emoji with an invisible character behind it, so only ever add to the end of `JOBS`.
- **Cache timer:** `Transcript::cache` reads the time and lifetime from the usage of the last answer. OMP can
  keep a cache alive for longer, so it is the least that is left.
- **Keep warm** (`warm.rs`): asks the add-on over its listening line (`ReplyAnswer.warm`) for a question on the side:
  `ctx.runEphemeralTurn` in OMP, `$.model.fork` in Claude Code, without an effort of its own (that could rewrite the
  cache). `ModMessage::Warmed` says how much came from the cache. It never asks once the cache has run out, and stops
  when a chat was read anew. OMP's own warmer ends 30 minutes after a turn, so it never helps a one-hour cache.
- **Usage** (`usage.rs`): `omp usage --json` and `agy usage --json`, at most every 5 minutes. One ring for all, and one for each service under
  the mouse, in the color of its company; the number warns.
- **Sizes:** `--s` is the text, `--b` the bubbles, `--t` the small buttons and `--w` how wide the strip of bubbles is
  (`dock.css`). The chat uses the same ones, or its strip wouldn't fit over the dock.
- **Stacks** (`stack.ts`, used by the dock and the chat): agents of one project share a spot, who needs the user on top.
  Under the mouse they are laid out along the edge, and push those after them away (`makeRoom`). They stay so until the mouse leaves the row, and the ones
  before them never move, except at the end of the screen. The first bubble has the same place spread out or stacked (`shift`). The window is longer by that (`over` in `dock_fit`), also past the screen. In a corner they lie over their neighbors.
  Spread out, each has its own icon large and the project's in the corner, but not the one that leads (`own_faces`, `addOwnFace`).
  Names under them (`bubble_names`) make each longer: `pitch` and `nameRoom` in `dock-ui.ts`, `--pitch` and `--name` in `dock.css`; `faceAt` is the middle of the picture.
  With `dock_unfolded` (the arrows next to the gear) each has a spot of its own (`spots`), as far as they fit. Laid out they keep their
  order of appearance. Sub-agents have no bubble; they are in the line above the message field.
- **The card and the chat window** (`chat.rs`, `chat.ts`) read the agent's own session file with
  `crates/transcript`, so they work for sessions that started before us, and cost the agent nothing. The
  page asks once a second; only what was added is read and sent. OMP's file is a tree (going back starts a
  new branch): show the branch its last line is on. Its pictures are in `~/.omp/agent/blobs`.
- **The chat is the dock popped out**, not a window of its own: no title bar or taskbar button. Its page draws
  the same bubbles in the same place (`chat_pop` returns the offset), so the swap doesn't show, and the panel
  grows out of the strip behind them. It goes back after sending, on Esc and when the user goes to another window, unless pinned.
  On a small screen the bubbles go before the meters and the media button (`uncover`).
  When a program comes in front by itself (an agent opens a page), the chat takes the keyboard back: `stay.ts`, `foreground::take_back`.
  Dragging an edge resizes it around the dock (`chat_resize`); the size is kept in `chat_size`.
- **Where it is** (`classify::DockPlace`): a side, the top, the bottom, or a corner, where the bubbles fan out
  (`fan.ts`). Dragging snaps it live (`dock_drag`). The page gets it as body classes: `flat`, `corner`, `right`, `bottom`.
- **Each half of a bubble has its own card** (`halves.ts`): `dock_halves` says which half is the first (by the
  screen edge, or the left one), `half_first` and `half_second` what they show, both with Shift. With `shift` there are no halves and Shift switches. "Chat so far" is `Glimpse.recent`, read only when asked for. Shift is polled (`shift_held`), as the dock never has the
  keyboard. The half only changes once the mouse rests on it, since the way to the card leads over it.
- **The plan and the helpers** (`work.ts`) are the same in that card and above the chat's message field. What a
  helper was asked is read once from the start of its file, its report from OMP's `<Name>.md`.
- **What a project is called** (`labels.rs`, `projects.json`): bubbles, agents and jobs go by it, so a second folder of the same name
  gets another one, `Website (Work)`. Window titles have the folder's own name: `labels::folder_name`.
- **The settings** are a view of the chat window (`#settings`), opened by the gear or the tray icon.
- **Catch me up** (`catchUp` in `chat-ui.ts`) sends a message like any other, and marks all read only once it was sent. It is
  hidden while the agent asks something, since OMP closes its form when a message arrives.
- **What isn't sent** (`drafts.ts`) is in the browser's storage, by session, for the dock and the chat alike.
- **Search** (`search.rs`): the names at once, then all that was said, read into memory at the first search (4 GB of files took
  5 s) and dropped after 10 minutes. Clicking a hit goes to that message (`goal` in `chat.ts`).
- **Right-clicking a bubble** puts a field in its card. The dock can't take the keyboard otherwise, so that
  clicking it leaves the user where they are; `dock_type` lets it for as long as they type. In the open chat `bubbleMenu` offers the same.
- **Starting an agent** (`projects.ts`, `roles.rs`): a chat, or a lasting agent (below). Our roles are in `app/src-tauri/roles/*.md`, the
  user's in `%APPDATA%\mouse-alerts\my-agents.json`. The brief is kept per session in `briefs\<session>.md` and goes
  along as `--append-system-prompt` each time OMP is started for it, or the chat would lose its role. Codex is
  asked to read the file instead.
  One with a role speaks first: `OPENER` asks it for a quick look, a hello and a few suggestions. OMP gets that as a
  hidden message from our extension (`MOUSE_ALERTS_OPENER`), the others as their first prompt. One without a role says
  hello too (`greeter`): a session in a terminal gets its bubble with its first turn.
- **Right-clicking a field** pastes (`paste.ts`): the app presses Ctrl+V, so pictures work too. With text selected
  the usual menu comes, to copy it, and on a misspelled word, to correct it. Which it is only WebView2 knows (`spelling.rs`).
- **Open questions** (`openQuestions` in `chat-ui.ts`, `open-questions.ts`): what the agent asked since the user last wrote. A quick reply
  to one that isn't the last thing it said goes with the question and when it was asked (`answerTo`); time alone doesn't matter to it.
  Several can be answered in one message. Those it doesn't name stay open, by the words that such a message begins with.
- **Writing to an agent** goes over a line its add-on always keeps open (`ModMessage::Listen`), so it needs
  no alert. OMP gets it as a steer; Claude Code at its next step (`wait: false`). An older add-on only has
  the line of its alert, once it is done.
- **Answered in the terminal:** a session that goes from waiting to working takes its approval or question
  off the screen.

## Agents write to each other

`team.rs`, tool `message_agent` (`ModMessage::Say`): from one agent of a project to those it names. There was a group chat with the user until
0.4.4; it posted the last words of a turn, which often weren't the answer, and nobody knew where to answer whom. Don't bring that back:
what an agent says in its chat is always for the user, and only the tool reaches another agent.

- **It goes in as a prompt**, `[Message from Shop]` with a note behind it for the agent only (`message_from` in `transcript`). The transcript takes it apart
  again (`Item.by`), and the chat shows it as from that agent, not from the user.
- **A sleeping one wakes up** (`crew::awake`). With `later` it waits until that one works anyway (`works`), and always while that one asks the user
  something: a message would close its form.
- **Nothing for the user:** a turn that ends with `-` (`NOTHING_TO_SAY`) shows nowhere and raises no alert.
- **After `MOST_ALONE` messages** for each agent without the user, the tool refuses and has the agent ask them. Writing to any of them starts the count over, as does an hour without a message.
- **Names** are kept in `%APPDATA%\mouse-alerts\teams\<project>.json`. `role_of` reads the role from `briefs\<session>.role`.
- **Who leads:** the lasting agent that does (`crew.rs`), else the one with the lead role or a title like `LEAD: …`, else the first. With a message the lead reads
  what the busy ones are on (`others_do`).
- **Two on one file** (`files.rs`): the OMP extension asks before each `write` and `edit` (`ModMessage::Change`). A change to
  a file that a busy agent of the project changed since it last began is refused once, and goes through when repeated.
  Helpers count as their main agent (by process). Files changed by a shell command or a script aren't seen.
- Claude Code and Codex in a terminal aren't reached.

## The project drawer

`drawer.rs` + `drawer.ts`: agents describe buttons and controls for a project in `<project>/.mouse-alerts/drawer.json`;
a project without one has an empty drawer, where the user can ask for it. `app/src-tauri/drawer-guide.md` is the format, written
for agents: the app puts it in `%APPDATA%\mouse-alerts` at startup, and `drawer::rule` (in the add-ons, next to
`CHOICES_RULE`) points to it. Change the guide together with the code; a test reads its example.

- **Agents write that file**, so nothing in it runs before the user has seen the exact command and agreed. What they
  agreed to is in `%APPDATA%\mouse-alerts\drawers.json`, by project and command, never in the project. The page sends
  the item back, and Rust looks it up in the file again: keep both checks.
- Paths stay in the project, also through links. A control changes one value in a `.json` file and nothing around it,
  and never one in a dot-folder.
- A worktree without a drawer of its own has that of the main checkout.
- The window grows by the drawer (`chat_drawer`), on the side away from the screen's edge; `--d` keeps the chat its width.

## Lasting agents

`crew.rs`, brief in `roles/crew.md`: a name, a job and notes in one project, kept in `crew.json` and `crew\<id>.md`. It runs in `program`: OMP or one of `kinds::KINDS`.

- **Its chats come and go.** `chats` has all of them, `chat` the one it goes on with; none after the user ended it. Then its session
  for the pages is `crew:<id>`, whose page is that of My PC (`goHome`, `Home`). Each new chat gets a new brief: job, others, notes.
- **Notes before a new chat** (`noting.rs`; not My PC, which is for quick questions): **+ New chat** and **End session** ask the old chat to bring its notes up to date, unless they are
  newer than what was said (`is_behind`). `crew_start` waits for that, 3 minutes at most. Its answer is kept `quiet`: no alert, nothing unread.
- **Who leads** is a flag (`leads`), one per project, that the user passes on: `make_lead` keeps it one, `team::lead_passed` asks the old one for a
  handover and tells the new one. The lead's instructions (`roles/lead.md`) are in its brief only while it leads. An old `role: "lead"` becomes the flag at load.
- **A team** is hired in one go (`crew::hire`). Only the lead, or the first, starts and says hello; the others have no chat until someone writes to them.
- **What the user asked for** (`asked.rs`, `asked.ts`): a list per project in `asked\<project>.json`, which agents change with the tool `asked_list` and the user ticks off.
- **A chat for one job** (`asked::start_chat`, brief in `roles/errand.md`) comes from the tool `start_chat`, after a card (`start` in the question). It is an entry on
  that list (`session`), and ends after an hour of rest once the entry is over.
- **Asleep:** after an hour of rest its program ends, but `dock_state` still lists its chat, and `crew::awake` starts it when the user
  or another agent writes to it. **Resting** is what the user does: no bubble, only on the project's page.
- **What it runs in** (`protocol::Runs`: program, model, level): empty means as in the chat that starts it (`omp::like`), `default` what the user set for the
  program. OMP gets it as `--model` and `--thinking`; the others are switched right after the start (`set_up` in `omp.rs`), so their hello may still be in the usual
  model. The cards show it (`runs.ts`), and `program_models` says what there is: of programs other than OMP only while one runs.
- **Hiring from a chat:** the tool `suggest_agent` in the OMP extension and `tools.rs`, whose description says when to offer it. It is a question with
  `hire` in it (`renderAsk` makes the card), and after a yes `ModMessage::HireTeam`; `Hire` is that of an add-on from before 0.4.4. `know` becomes the first notes of the new one.
- `project:<folder>` as a session means the project's page, for its drawer.

## Claude Code, Codex, OpenCode and Antigravity in the background

They run in the host (`--host-acp`), where a `Translator` (`kinds.rs`) turns what they say into the lines `omp.rs` knows, so that to
the app they look like an OMP. Another program is a line in `KINDS`, an `Agent` in `transcript`, and a translator.

**What a helper asks stays** when the turn of its agent ends or is stopped, in each of them: only its own end takes it back (`drop_open`).
**No login:** `kinds::not_logged_in` is the text for it, and the chat page puts a button under exactly that text, which opens a terminal
(`log_in` in `omp.rs`).

**Claude Code** (`claude.rs`) is the user's own `claude -p` with stream-json both ways, as the Agent SDK runs it.

- It keeps its chat in its own file, in `~/.claude/projects`; `isSynthetic` hides the opener there. Approvals and questions are
  `can_use_tool` requests; an approval for the session never goes into the user's settings.
- Our hook and mod run in there too. `MOUSE_ALERTS_HOSTED` holds the session's id: the hook then leaves `Stop` and
  `PermissionRequest` to the app, but still queues heavy commands. The mod must not leave a process open there: Claude Code
  takes no further prompt until it ends.
- Keep warm is a `side_question`, which reads the cache and isn't in the chat.
- One in a terminal still works through the hook and the mod.

**Codex** (`codex.rs`) is `codex app-server`, its own protocol (`codex app-server generate-ts` writes it all down).

- A message while it works is `turn/steer`, which needs the id of the turn; until that is known it is held. Its helpers are threads of
  their own, so anything about another `threadId` is left out.
- A yes for the session is `acceptForSession`. Never send `acceptWithExecpolicyAmendment`: that changes the user's rules for good.
- Its hook runs with an id we can't know beforehand, so with `--provider codex` any `MOUSE_ALERTS_HOSTED` is enough.

**Antigravity** and **OpenCode** (`acp.rs`) speak the Agent Client Protocol.

- Antigravity takes extra instructions as `_meta` in `open_session`; OpenCode as files, in `OPENCODE_CONFIG_CONTENT` (`Setup::envs`).
- OpenCode gets one message at a time, as newer ones refuse a second. Its "Always allow" is saved for good, so it isn't offered. By its
  own defaults it asks for nothing. When its model doesn't answer it tries again without a word: only its log says why (`acp::trouble`).
- They and Codex have the chat written down (`book.rs`) in OMP's form, in `%APPDATA%\mouse-alerts\chats\<program>\<session>.jsonl`. The first line has the
  program's own id of the chat (`own`), to go on with it.
- They have no extension of ours, so `speak_for` in `omp.rs` does what it would: status, alerts and approvals.
- Questions of theirs, and of tool servers, are ACP's `elicitation/create`, which we announce in `initialize`.
- Our tools come from `tools.rs` (`--tools`), an MCP server the agent starts itself. Antigravity gives up on a tool after 3 minutes,
  so the hire card answers with a message when the user takes longer.
- Antigravity takes no message while an approval is open; `held` keeps it until then.
- Not there: Keep warm, taking turns with heavy work, and a bubble for an `agy` in a terminal.

## My PC

The agent without a project (`pc.rs`, brief in `roles/pc.md`): an OMP without a terminal in `%APPDATA%\mouse-alerts\My PC`,
whose bubble is always first in the dock (setting `pc_agent`). While it doesn't run its session is `pc`.

- **Limits:** it reads anything but asks before it changes, runs or sends something. `pc::options` gives those to every OMP
  started in its folder, so going on with an old chat can't lift them. Leave `task`, `eval` and MCP out of its tools:
  what those start doesn't ask.
- **Its own tools** are in the OMP extension, only when `MOUSE_ALERTS_PC` is set: `tell_agent` (`ModMessage::Tell`, asks
  first), `open_chat` (`ModMessage::OpenChat`, doesn't ask: the new chat only says hello), `start_project` (the same with a `task`,
  after a card like that for hiring: `start` in the question; `roles::start_project` makes the folder) and `keep_notes` (writes only
  `notes.md`, which goes into the brief of each new chat). `pc.md` also explains Mouse Alerts: keep it up to date.
- It ends after an hour of rest. A chat that has ended stays ended: its bubble opens an empty page (`goHome("pc")` in
  `chat.ts`, `here()` is `pc` there) with the earlier chats, and the first message starts a new one. **+ New chat** opens that page too.

## The PC meter

`load.rs` + `load.ts`, under the ring for the AI accounts: processor, memory and graphics, and how much of it the agents of
each project use: everything their process started, and any program started with a path in a folder of that name. It measures while the chat is out or agents are open. Don't add up the graphics memory
of processes: Windows gets some wrong by hundreds of GB. `TURNS` lists projects that limit their own runs with a folder of
numbered files; Critterra Wilds is the only one.

## Sharing the PC

`jobs.rs` gives the heavy commands of all agents their turn; `crates/turns` decides. Setting `[turns]`, page "Sharing the PC".

- **Before each command** the agent's add-on asks (`ModMessage::Job`): the OMP extension in `tool_call`, Claude Code and
  Codex through `PreToolUse` in the hook exe. The answer may take a while. OMP gives a handler 30 s, the hooks have 540.
  After that the command is refused, and the agent told to run `mouse-alerts-hook.exe --turn <id>` and then its command.
- **Which are heavy:** `command.rs` knows the usual ones. All others are watched, and those that turn out heavy take turns
  from then on. What was measured (`%APPDATA%\mouse-alerts\jobs.json`) beats the agent's hint (`# job: large, about 10 min, why`).
  It is kept by `Command.key`, so what takes much more or less of the PC needs a key of its own (`--window`), and a line of
  commands has that of all its parts. Of memory it expects the second highest of the last 6 runs, or the lowest when the agent says small.
- **Whose process:** the parent's job, else the agent's job that has most words of the process's command line in its own (`command::words`).
  Helpers share their agent's process, so "the latest job" alone credits jobs with the work of others, and wrong sizes hold up the whole line.
- **Shares, not numbers** (`turns::share`), so it fits any PC. One job may always run. A small one passes a big one; after 5 minutes only if
  the big one won't start later for it (`Board::delays`), or can't start for long anyway (`PATIENCE`): the PC must not stand idle for it.
  A quick one (90 seconds or less, `squeezes_in`) goes even when the PC is full, one at a time, if the memory for it is free.
- **Fails open:** when the app isn't running or something breaks, commands just run.
- **Safety** (`safety.rs`): short of memory or hung, it first holds new jobs, then ends the biggest job of an agent, one at a
  time. It never touches what isn't under an agent. Don't try it by filling the memory: it has tests.
- **The lead of a project** (`team::leader`) may order its waiting jobs: `mouse-alerts-hook.exe --order <ids>`, known by the
  processes above it. `Board::reorder` only trades places among that project's own, and the user's "Start now" beats it. It hears
  of the line (`line_for`) with a message of another agent or its next command, when two or more wait. It is never woken for it.
- **`limits.json`** is for projects that count their own runs: Critterra Wilds' `tools/godot/run.js` reads it.
- What agents are told is `RULE`: an add-on brings it, or `SessionStart` and `SubagentStart`. Codex has no line to it, so
  notes for it wait for its next command.
- **Codex runs hooks through cmd.exe and breaks quotes**, so `commandWindows` has the short folder name (`GITREP~1`).
  Changed hooks have to be trusted again with `/hooks`.

## OMP

`omp-extension/index.js` talks to the pipe itself; the hook exe isn't involved. Its readForm tests are
in `app/src/omp-extension.test.js`. It is installed in `~/.omp/agent/extensions/mouse-alerts`, and
OMP loads it at session start.

- **Finished:** `agent_end` without `willContinue`, main agent only, not after Esc. OMP holds that
  back while a background job or sub-agent can still wake the agent. `session_stop` is not enough: it
  is skipped when background work ends without waking the agent.
- **Questions** (`ask`): `readForm` turns the HTML form into the same `questions` Claude Code sends. The
  answers go back with `pi.sendUserMessage`; OMP closes its form when a message arrives.
- **Plans:** `plan_review_requested` → `ctx.resolvePlanReview`, in a terminal. In the background it is a dialog with `planFilePath`
  (`plan_in` in `omp.rs`).
- **Approvals:** `tool_approval_requested` → `ctx.resolveToolApproval`. The box and OMP's own dialog
  are both live; whichever is answered first wins, and hanging up the pipe withdraws the box.
- A throw in a socket callback would crash the user's OMP session, and a throw in `tool_call` blocks
  the tool. Keep both impossible.
- `window_title` is what OMP puts in the terminal tab; `foreground::is_watching` uses it for
  `suppress_in_vscode` ("Hide when I'm there" in the panel).
- The extension sets `MOUSE_ALERTS_OMP=1`. The hook exe exits when that is set and the payload has no
  `session_id`, so a project's older hand-made OMP bridge doesn't alert twice.
- To test: a temp `PI_CODING_AGENT_DIR` with a `models.yml` provider pointing at a fake local server.

### OMP in the background

- Each one has a host: a copy of `app.exe` (`%APPDATA%\mouse-alerts\bin`) started with `--host`, which runs
  `omp --mode rpc-ui` and passes its JSON lines through the pipe `mouse-alerts-omp-<session>`. So agents survive
  a rebuild or restart of the app, which finds them again by listing the pipes (`omp::run`).
- Our extension works there as in a terminal: alerts, questions, approvals and statuses come from it. With
  `MOUSE_ALERTS_BACKGROUND=1` its requests are `patient`: nobody else can answer, so they wait forever and are
  asked again after the app was away. RPC `form` requests are ignored for that reason; the other dialogs
  (plans, logins, other extensions) become questions in `omp::asked`.
- The conversation still comes from the session file. RPC only adds what isn't in it yet (`Live`).
- Its own approval dialogs are left out when our extension has listed the one for the same step (`asks_approval`).
- OMP refuses to start a chat whose model is gone; `start` then tries once more with the user's default one.
- `omp_do` takes only the commands the page needs. OMP makes no titles in this mode, so the first message is it.
- When testing, start the app through `explorer.exe`: a shell that kills its children takes the hosts along.

## Settings

Settings live in `classify::Config` → persisted to
`%APPDATA%\mouse-alerts\config.toml`, edited in the settings.

Pause / exit-fullscreen (settings → **Alerts and sound**):

- `pause_on_alert` (default `true`), `exit_fullscreen_on_alert` (default `false`),
  `game_mode` (default `false`; suppresses the other two and greys them out, and see
  "When it is quiet").
- Fires **only on the user's OK click** of a **Notification or Question** alert
  (the qualifying kinds) — never on Approval, the × close, or auto-dismiss. So
  intentionally ignoring an alert stays silent (and the OK click also grants the
  `SetForegroundWindow` privilege the Esc needs).
- The watched foreground window handle is captured in `present()` when the box
  appears (before the box steals focus) and stored in `AppState.engage_hwnd`. On
  OK, `engage_alert` runs: exit-fullscreen = `SetForegroundWindow(target)` +
  `SendInput(Esc)`, only if the window is still fullscreen; pause =
  `pause_active_media(keep_spotify_playing)` — the **SMTC** path
  (`GlobalSystemMediaTransportControlsSessionManager`). It pauses the **current**
  media session **only if it is actively `Playing`** (so it never starts playback,
  unlike the old `VK_MEDIA_PLAY_PAUSE` toggle), and skips the session when
  `keep_spotify_playing` is on and it's Spotify (matched by `SourceAppUserModelId`).
  Best-effort: any WinRT failure does nothing — never falls back to a key toggle.
- **Ordering matters — `engage_alert` runs exit-fullscreen FIRST, pause LAST.**
  Originally the pause was a system-wide media *key* injected while the alert box
  was foreground; if pause ran first and exit-fullscreen then stole foreground, the
  foreground change raced and dropped the queued key (fullscreen videos exited but
  kept playing). The SMTC pause targets a specific session and is more robust, but
  the exit-first / pause-last order is preserved (the video is windowed and the
  foreground is stable by the time pause is sent).

Config-key casing: snake_case in `config.toml` / `set_setting`; camelCase in
`get_settings` JSON / the frontend.

## Quick replies

The user's own replies, offered as buttons under what an agent said, in the box and the chat.
`classify::resolve_quick_replies`: case-insensitive substring rules matched against the agent's last message,
falling back to a default set. Edited in the settings under **Quick replies**; kept in
`classify::Config.quick_reply` (`[quick_reply]` + `[[quick_reply.rule]]` in `config.toml`).

The side-button menu, the local AI (suggestions, summaries, prompt clarifier) and its benchmark were removed in
2026-12. Their tables in an old `config.toml` are ignored.

## Voice

`voice.rs` + `voice.ts`, both done by OMP on this PC; the buttons only show when it is installed and `voice` is on
(`data-voice` on the page).

- **Talking** needs an OMP that stays open: `omp --mode rpc-ui --no-session …` with `voice.yml` on top of the user's
  settings. It starts at the first use (0.5 s; the very first downloads the model) and goes after 5 idle minutes, as
  it takes about 250 MB. `dictate` runs one dictation and returns all of it; `ma://dictation` brings what is heard
  meanwhile. OMP only listens to Windows' default microphone, so the page names that one when it hears nothing. It stops by itself when its window goes away, and leaves the field alone once the user types in it.
- What was said is never sent by itself. Enter while it listens waits for the last words, then sends.
- **Reading out** is `omp say` for each bit of text, about as fast as it is spoken, so the page has the next bit made
  while one plays. English only.

## Box-show diagnostics & recovery

Every alert-box show is logged to `%APPDATA%\mouse-alerts\box.log` (rotated to
`.old` at 256 KB) by `app/src-tauri/src/boxlog.rs`: a `present: emit` line when
the payload goes to the webview and a `show:` line from `box_ready` with the
final position/visibility. An `emit` with no following `show:` means the
frontend broke between `ma://show` and `box_ready` — check that log FIRST for
any "sound played but no box appeared" report. `presenter::deliver` waits 5 s for
`box_ready`; without it, it rebuilds the box window and tries once more, and if that
fails too it restarts the daemon and the alert resolves as Ask. (Before 2026-12 a dead
box page went unnoticed: one episode lost every alert for a week.) A window can only be
rebuilt OFF the main thread (`rebuild_window`): its label is released by the main event
loop. The show path also self-heals three
failure modes seen around display-sleep cycles (DP monitors detach when
displays sleep, so window coords can go stale): a failed cursor read centers on
a live monitor instead of leaving the stale position, a minimized box (Win+D
while it was up) is unminimized before show, and a post-show rect that overlaps
no live monitor (`foreground::rect_on_any_monitor`) is re-centered. Tray →
**Reset alert window** destroys and recreates the box window from
config (re-running the launch warm-up) for anything the self-heal can't reach,
e.g. a WebView2 renderer whose composition surface died; a pending alert
resolves as Ask.

## Testing alerts manually

Real alerts need a hook event. To fire one on demand, inject a framed `Request`
into the pipe with the committed helper:

```sh
powershell -File scripts/trigger-alert.ps1 -Kind notification -Delay 7
# -Kind notification|question|approval ; -Delay = seconds before sending,
#   so you can focus a fullscreen video before the box pops.

powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?"
```

Frame = 4-byte LE length + JSON `{kind, project, project_dir, tool, summary,
detail, last_message}`; the daemon replies `{decision}` once
you click (allow/deny/ask).

## Conventions

- Windows-only. The default shell is **PowerShell 5.1** — keep `.ps1` files
  ASCII-only (non-ASCII like em-dashes break the 5.1 parser).
- Branch for changes; commit/push only when asked.
