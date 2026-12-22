# CLAUDE.md

Operational reference for working on **Mouse Alerts** — a Windows 11 system-tray
daemon (Tauri v2: Rust + WebView2 + TypeScript) that replaces Claude Code and Codex
terminal approval prompt with a box at the mouse cursor, even over fullscreen
video. User-facing overview lives in `README.md`; this file is the build/deploy
and behavior reference for an agent working in the repo.

## Architecture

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
  (the settings, a view of the chat window), `ai-window.ts` (the AI settings & benchmark window), tested with Vitest.

Flow: agent hook → `mouse-alerts-hook.exe` → pipe → daemon `present()` → box at cursor →
user clicks → decision back through the pipe → hook → agent.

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
- **Release vs dev build:** the shared/installable build enabling the in-app updater is
  `cd app && npx tauri build --features updater` (needs the signing-key env vars; see
  `docs/RELEASING.md`). The everyday rebuild stays `npx tauri build --no-bundle` (feature
  off — never self-updates). The updater is driven from Rust (`app/src-tauri/src/updater.rs`),
  so no capability/permission changes are involved.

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

- `PermissionRequest`, matcher
  `"Bash|PowerShell|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion"` →
  `mouse-alerts-hook.exe`. The matcher lists which tools fire an alert; add a tool
  name to cover it. (`PowerShell` was added 2026-06 — this Claude Code harness
  exposes a separate `PowerShell` tool distinct from `Bash`, so PowerShell
  commands need it explicitly or they never reach the daemon.)
- `Stop` → `mouse-alerts-hook.exe` (the "Claude is waiting" nudge — fires at the
  end of every turn).

Hook config changes apply to **new/resumed** Claude Code sessions only.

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

**Background-task suppression:** a **Notification** is silently dropped when Claude only
paused to wait on a background task — the hook reads the `Stop` payload's `background_tasks`
array (Claude Code ≥ 2.1.145) and sets `Request.has_background_tasks`; the daemon suppresses
via `server::suppress_notification` when `classify::Config.suppress_on_background_tasks`
(default `true`, toggled in the settings) is on. Only Notifications
are affected (Approval/Question never carry the flag); older Claude Code omits the field, so
it degrades to always-notify. This is why a `Stop` notification can legitimately show no box.

**Sub-agents:** a hook payload raised inside a sub-agent carries `agent_id`. Those requests are
left to the terminal (`server::suppress_subagent`) unless `Config.subagent_alerts` (default
`false`) is on; the cost is that a blocked sub-agent waits unseen. A sub-agent *finishing* fires
`SubagentStop`, which we don't register. While sub-agents run, the main agent's own `Stop` lists them
in `background_tasks`, so the suppression above covers it.

## Replying from the box (Claude Code)

The `Stop` hook still raises the alert and still never waits. The mod only carries the answer:

1. `session.start` sets `MOUSE_ALERTS_REPLY=2` (`1`: an older mod, no pictures); the hook exe inherits it and sends `can_reply`
   (not for `claude -p`, which never takes another prompt).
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
`ai_answers` keeps the AI-summary dots away while the local AI isn't running.

**Message formatting:** `markdown.ts` builds elements from `marked`'s tokens. Never put agent text in
`innerHTML`: this page can approve commands. Pictures in a message load through `load_picture`: files
on this PC's drives only. Web ones are links, since fetching one would let agent text phone home.
`viewer.rs` + `viewer.ts` pop a picture out of the box: a clear window over the monitor's work area,
created on first use and then hidden, on which the picture animates from where it was clicked. While
it is open nothing takes the box away (`viewing`); it closes when it loses focus.

## The dock

`dock.rs` + `dock.ts`: a bubble at the screen edge for each agent (working, needs you, finished, stopped).
It is a window that never takes focus, made when the first agent shows up and hidden when there are none or
a full-screen window covers its monitor, except one of a browser or player (`is_video_app`). Tucked away it is 4 px wide and invisible (12 with the curve
that shows while someone waits for the user), and widens before the bubbles slide out: a wider one would
swallow clicks meant for what is under it. Nothing in it moves on its own, to keep it
free. Finished turns still pop a box; the user wants to be told.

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
- **Icons** (`icons.rs`): the user's choice (`icons` in the config, by git root), else the icon file nearest
  the project's root, else the emoji of the title or initials.
- **Cache timer:** `Transcript::cache` reads the time and lifetime from the usage of the last answer. OMP can
  keep a cache alive for longer, so it is the least that is left.
- **Usage** (`usage.rs`): `omp usage --json` and `agy usage --json`, at most every 5 minutes.
- **The card and the chat window** (`chat.rs`, `chat.ts`) read the agent's own session file with
  `crates/transcript`, so they work for sessions that started before us, and cost the agent nothing. The
  page asks once a second; only what was added is read and sent. OMP's file is a tree (going back starts a
  new branch): show the branch its last line is on. Its pictures are in `~/.omp/agent/blobs`.
- **The chat is the dock popped out**, not a window of its own: no title bar or taskbar button. Its page draws
  the same bubbles in the same place (`chat_pop` returns the offset), so the swap doesn't show, and the panel
  grows out of the strip behind them. It goes back after sending, on Esc and on losing focus, unless pinned.
  Dragging an edge resizes it around the dock (`chat_resize`); the size is kept in `chat_size`.
- **Where it is** (`classify::DockPlace`): a side, the top, the bottom, or a corner, where the bubbles fan out
  (`fan.ts`). Dragging snaps it live (`dock_drag`). The page gets it as body classes: `flat`, `corner`, `right`, `bottom`.
- **Each half of a bubble has its own card** (`halves.ts`, setting `dock_halves`): the to-do list by the screen
  edge, the messages on the other half, both with Shift. Shift is polled (`shift_held`), as the dock never has the
  keyboard. The half only changes once the mouse rests on it, since the way to the card leads over it.
- **The plan and the helpers** (`work.ts`) are the same in that card and above the chat's message field. What a
  helper was asked is read once from the start of its file, its report from OMP's `<Name>.md`.
- **The settings** are a view of the chat window (`#settings`), opened by the gear or the tray icon.
- **Right-clicking a bubble** puts a field in its card. The dock can't take the keyboard otherwise, so that
  clicking it leaves the user where they are; `dock_type` lets it for as long as they type.
- **Starting an agent** (`start.ts`, `roles.rs`): folder, program, role. Our roles are in `app/src-tauri/roles/*.md`, the
  user's in `%APPDATA%\mouse-alerts\my-agents.json`. The brief is kept per session in `briefs\<session>.md` and goes
  along as `--append-system-prompt` each time OMP is started for it, or the chat would lose its role. Codex is
  asked to read the file instead.
- **Writing to an agent** goes over a line its add-on always keeps open (`ModMessage::Listen`), so it needs
  no alert. OMP gets it as a steer; Claude Code at its next step (`wait: false`). An older add-on only has
  the line of its alert, once it is done.
- **Answered in the terminal:** a session that goes from waiting to working takes its approval or question
  off the screen.

## OMP

`omp-extension/index.js` talks to the pipe itself; the hook exe isn't involved. Its readForm tests are
in `app/src/omp-extension.test.js`. It is installed in `~/.omp/agent/extensions/mouse-alerts`, and
OMP loads it at session start.

- **Finished:** `agent_end` without `willContinue`, main agent only, not after Esc. OMP holds that
  back while a background job or sub-agent can still wake the agent. `session_stop` is not enough: it
  is skipped when background work ends without waking the agent.
- **Questions** (`ask`): `readForm` turns the HTML form into the same `questions` Claude Code sends. The
  answers go back with `pi.sendUserMessage`; OMP closes its form when a message arrives.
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
- `omp_do` takes only the commands the page needs. OMP makes no titles in this mode, so the first message is it.
- When testing, start the app through `explorer.exe`: a shell that kills its children takes the hosts along.

## Settings

Settings live in `classify::Config` → persisted to
`%APPDATA%\mouse-alerts\config.toml`, edited in the settings.

Pause / exit-fullscreen (settings → **Alerts and sound**):

- `pause_on_alert` (default `true`), `exit_fullscreen_on_alert` (default `false`),
  `game_mode` (default `false`; a master switch that suppresses the other two and
  greys them out).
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

## Quick Replies (mouse-driven canned responses)

Press a side mouse button (default **MB5**; configurable to MB4) while **VS Code is the
foreground window** to pop a small palette of canned replies at the cursor; clicking one
restores focus to VS Code and types the reply + Enter (no keyboard). For replying to Claude
Code without leaving the mouse.

- A global `WH_MOUSE_LL` hook (`app/src-tauri/src/mouse_hook.rs`) swallows the configured
  XBUTTON only when enabled AND foreground is `Code.exe`; elsewhere the button passes through.
  It captures the foreground HWND on the press and signals the palette.
- The palette (`app/src-tauri/src/palette.rs` + `app/src/palette.ts`) is a **non-focusing**
  window (`"focus": false`), so VS Code stays foreground while it's up. `request_show` is a
  **toggle** driven by a `PALETTE_VISIBLE` atomic: pressing MB5 again dismisses it (the press
  still reaches the hook because the palette never stole focus). It also auto-dismisses when the
  cursor stays away (a mouse-away watcher, like the alert box) or on Esc (best-effort). On pick,
  `foreground::type_text` does `SetForegroundWindow(captured)` + Unicode `SendInput` + Enter
  (no clipboard).
- Which replies show is decided by `classify::resolve_quick_replies`: case-insensitive
  substring rules matched against **Claude's last message**, falling back to a Default set
  when no rule matches. (Deterministic numbered-option extraction was removed 2026-07 — it
  fired on any numbered list, not just menus; the AI suggestions cover menu answers now.)
  The last message is cached from the **Stop** hook (`last_assistant_message`, else parsed
  from `transcript_path`) via `Presenter::observe`.
- Edit replies/rules on the settings' **Quick replies** page. Config lives in
  `classify::Config.quick_reply` (`[quick_reply]` + `[[quick_reply.rule]]` in `config.toml`).
- Tray **Test palette** shows the palette on demand (targets the current foreground window).
- **Per-project cache:** `app/src-tauri/src/turn_cache.rs`'s `TurnStore` keyed by project name
  (a `HashMap`, capped at `MAX_PROJECTS = 8`, evicting the least-recently-turned project) replaced
  the old daemon-wide single cache, so multiple concurrent Claude sessions don't cross-contaminate
  replies. On MB5, `TurnStore::resolve_project` picks which project's cache to serve: a unique
  substring match of the foreground VS Code window's **title** against a cached project name wins;
  otherwise it falls back to the most-recently-turned project (the old daemon-wide behavior).

**AI suggestions:** an optional LLM-generated section below the canned replies. Generation is
kicked off in the background on every **Stop** (`Presenter::observe`) — never on the palette's
critical path — via `[quick_reply.ai]` (`classify::AiConfig`: OpenAI-compatible chat-completions
endpoint, `base_url` defaults to LM Studio's `http://localhost:1234/v1`, disabled by default) and
skipped entirely when `game_mode` is on or there's no `recent_messages` context. `crates/suggest`
owns the prompt, response parsing, and HTTP client; `TurnStore` tracks the in-flight generation's
abort handle per turn so a new turn cancels a stale one. Any failure (endpoint down, bad model,
parse error) is logged to stderr only — the live path never surfaces an error, it just shows the
rule-based palette without an AI section. If MB5 is pressed before generation finishes, the
palette opens rules-only and the AI section pops in live when the result lands
(`palette::ai_ready` → `ma://palette-ai` event), growing the palette upward without moving it off
the cursor.

The same generation call also returns a one-line **summary** of Claude's last message, shown
in the **Notification** box: the box reserves a fixed two-line shimmer slot at creation (so
the OK button, anchored under the cursor, never moves), swaps it for the summary when the
result lands (`presenter::alert_summary_ready` → `ma://alert-summary`, or from the `TurnStore`
cache if the box queued behind another alert), and quietly fades the shimmer out after 16 s if
nothing arrived. Notifications only — Approval/Question boxes never get a slot
(`server::summary_expected`).

**AI settings & benchmark:** AI config and model benchmark live in a dedicated **AI settings &
benchmark** window (`app/src/ai-window.ts`), opened from the tray context menu or the **Quick
replies** page's "Open AI settings…" button; the page keeps only the enable toggle. The
benchmark runs several installed models against compiled-in scenarios (plus the latest real
exchange when cached), timing cold/warm latency; results display in a **sortable comparison table**
or **side-by-side per-scenario view**. The last run persists to `%APPDATA%\mouse-alerts\benchmark.json`
(a data file, not config.toml). An optional `[quick_reply.judge]` frontier judge endpoint scores
each model's suggestions.

**Prompt clarifier ("Enhance prompt"):** an MB5 palette row (shown when `quick_reply.enhance.enabled`
AND the AI endpoint is enabled) that captures the current Claude Code draft, has the local LLM list
underspecified decisions (2-6 candidate answers each), walks the user through them in a focusable
Q&A window (`app/src-tauri/src/enhance.rs` + `app/src/enhance.ts`), and APPENDS the answers as a
`Clarifications:` block — the raw draft text and its `[Image #N]` chips are never rewritten.
Capture = `Esc Esc` (Claude Code saves the draft to `~/.claude/history.jsonl`) + `Up` (restores it,
image chips included); the daemon tails the jsonl for the new entry. Newlines are typed as `\` +
Enter (Ctrl+J is eaten by VS Code). Undo = a palette row replaying the exact backspace count
(`foreground::backspace_count`; `NEWLINE_BACKSPACES` is the calibration knob), cleared on use or on
the project's next Stop turn. Explicitly user-initiated, so NOT suppressed by `game_mode`. All
failures degrade silently (stderr only): capture timeout shows "Couldn't grab the prompt" (plus a
best-effort Esc, since Esc Esc on an empty input opens Claude Code's rewind menu); LLM failure
shows "Nothing vague found".

## Themes

`theme.css` holds every color, corner and bubble shape as tokens on `[data-theme]`; no other CSS file may have a
color of its own. `default` is the dock's look, `classic` the box's from before 0.3. Dreamwave Drive's site imports
`theme.css`, `chat.css`, `chat.html`, `dock-ui.ts` and `chat-ui.ts`: new fields there stay optional, new elements
`hidden`.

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
**Reset alert windows** destroys and recreates the box + palette + enhance windows from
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

powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?" -UserMessage "add the search shortcut"
# -LastMessage / -UserMessage prime the per-project turn cache without a real Stop hook, so
#   MB5 over VS Code pops the Quick Replies palette (and AI suggestions if enabled) for testing.
```

Frame = 4-byte LE length + JSON `{kind, project, project_dir, tool, summary,
detail, last_message, recent_messages}`; the daemon replies `{decision}` once
you click (allow/deny/ask).

## Conventions

- Windows-only. The default shell is **PowerShell 5.1** — keep `.ps1` files
  ASCII-only (non-ASCII like em-dashes break the 5.1 parser).
- Branch for changes; commit/push only when asked.
