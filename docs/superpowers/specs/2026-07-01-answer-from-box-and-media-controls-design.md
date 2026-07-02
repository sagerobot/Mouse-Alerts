# Answer-from-Box & Media Controls — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/answer-from-box` (proposed)

## Goal

Let the user handle a Claude Code **question** entirely at the mouse cursor — read
it in the box, click an option to answer it, and never look at the terminal — plus
give the box first-class **media control** so a video pauses the moment an alert
appears and resumes if you ignore it. Three pieces:

1. **Click-to-answer** — question option cards become clickable; clicking one
   selects it in Claude Code's native terminal picker via synthesized keystrokes.
2. **Auto-pause on appearance** — media pauses when a Question/Notification box
   appears (not only on the OK click as today), and resumes if the box is ignored.
3. **Pause/play button** — a manual media toggle on the box itself.

This is the follow-up to the "click-to-answer deferred to a spike" note in
`2026-07-01-alert-polish-design.md`. That spike is now done (see Feasibility).

## Feasibility (the spike, done 2026-07-01)

Two claude-code-guide research passes + the user's firsthand knowledge of the
picker settled the open questions:

- **The hook channel cannot answer.** `AskUserQuestion` is not a hook event;
  `PermissionRequest`/`PreToolUse` only return allow/deny/defer (+ `updatedInput` to
  *modify tool args*), never a chosen answer as a tool result. The Agent SDK's
  `canUseTool` can, but Mouse Alerts uses CLI hooks, not the SDK. **So answering is
  done by synthesizing keystrokes to the live terminal picker, not via the hook.**
- **No render race.** The terminal picker is **live and concurrent** with the box
  (user-confirmed) — it is the tool's own UI, not gated on the blocking hook. So the
  target UI is present the whole time the box is up.
- **Deterministic mapping (single-select).** The picker accepts **number keys**;
  real options are numbered `1..N` at the top; the "Other / type your own" and
  "chat about it" rows sit *below the line, numbered after* the real options. So
  clicking option N maps to key **N** with no index shift and no highlight
  dependence. AskUserQuestion caps options at 4 → always a single digit `1`–`4`.
- **Multi-select is a commit-row model.** You toggle options (arrows+Enter, or
  numbers), then navigate to a **"Submit answers"** row and select it to commit. The
  submit row's number is *not* fixed relative to our known options (it follows the
  Other/chat rows), so it cannot be blindly computed — this is the fragile part.
- **Reuse proven plumbing.** `SetForegroundWindow(target)` + Unicode `SendInput` is
  exactly what Quick Replies (`foreground::type_text`) and `engage_alert` already do
  reliably into `Code.exe`; the target window is already captured in
  `AppState.engage_hwnd` at box-show time.

## Reliability tiers (drives build order & fallbacks)

| Tier | Piece | Confidence |
|---|---|---|
| **Solid** | Single-select single-question click-to-answer (send digit `N`) | High — ship in v1 |
| **Solid** | Auto-pause on appearance + resume-on-ignore + pause/play button | High — fully in our control |
| **Best-effort** | Multi-select single-question (toggle + "Submit answers") | Needs the live keystroke spike |
| **Best-effort** | Multi-question walk-through (box re-renders per question) | Highest risk (timing/desync) |

## The overriding safety principle

**A wrong synthetic answer is worse than no answer.** Blindly firing digits/Enter
into a terminal has blast radius (a stray keystroke could mis-answer or leak into
the chat input). Therefore click-to-answer fires **only** when:

1. the captured target (`engage_hwnd`) is a `Code.exe` window (same gate as Quick
   Replies), **and**
2. the question mode is one we have verified we can drive reliably.

Whenever either is false — or we're otherwise not confident — we **fall back to
today's behavior**: show the question in the box and defer to the terminal (the OK
button). No guessing.

## Decisions (from brainstorming)

| Area | Decision |
|---|---|
| Answer channel | Synthesized keystrokes to the live picker (NOT the hook). Daemon-side, a variant of `engage_alert`. |
| Single-select | Click card N → send digit `N` (± Enter, locked by spike) → defer + hide. |
| Multi-select | Cards become toggle chips + a **Submit** button; on submit, replay toggles + the "Submit answers" commit keystroke. Best-effort. |
| Multi-question | **Collect-then-replay**: answer all questions in the box (no terminal contact), then one **Send** replays the whole macro. Falls back to "show Q1, defer all" if the spike shows it's unreliable. |
| Exit-fullscreen | **Unchanged** — stays gated on the answer/OK click (needs the SetForegroundWindow privilege; disruptive). Only *media pause* moves earlier. |
| Auto-pause | On appearance for **Question only** (respecting `pause_on_alert` + `game_mode`); pause current SMTC session only if `Playing`; set `auto_paused`. **Notification ("waiting") alerts do NOT auto-pause on appearance** — they pause only on the OK click (`engage_alert`), as before. (Revised 2026-07-01 post-live-test.) |
| Resume when the Question resolves | **Principle: stay paused only when you're heading to the terminal; otherwise resume.** On box-hide, resume the auto-paused media UNLESS a "heading-to-terminal" flag was set. Matrix (Question, `auto_paused` was set): answer-in-box → **resume**; **OK / "Answer in terminal"** button → **stay paused**; × close → **resume**; **mouse-away** timeout → **resume**; **click into VS Code** (focus dismiss) → **stay paused**; 600s backstop → **resume**; manual pause/play button → user controls (no auto-resume). Implemented via a `stay_paused_on_hide` flag set by exactly two paths — the OK button (`engage_alert`) and the VS-Code-focus dismiss; box-hide does `if auto_paused && !stay_paused_on_hide { resume }`. This requires distinguishing the two auto-dismiss triggers (mouse-away vs VS-Code-focus), currently collapsed. (Revised 2026-07-01 post-live-test — final model per user.) |
| Pause/play button | Manual toggle of the current session on the box; using it clears `auto_paused` (user took manual control → the box-hide handler won't also auto-resume). |
| Button labels | The defer button reads **"Answer in terminal"** on a Question box and **"OK"** on a Notification box (context-aware). × remains the pure dismiss; class/`data-action="ask"` unchanged (so the `primaryButton` cursor-anchor still resolves it). |
| Settings | New "Answer questions from the box" toggle. `pause_on_alert` reinterpreted as "auto-pause on appearance (+ resume on ignore)". No other new pause toggles. |

## Non-goals (YAGNI / deferred)

- **Answering via the hook / Agent SDK.** Blocked at the platform level today; if a
  native `AskUserQuestion` hook (GitHub #12605) ever ships, revisit.
- **Keeping a Question paused after you answer.** Superseded 2026-07-01: answering a
  Question now resumes media (see the resume row). To keep it paused, use the pause/play
  button (clears `auto_paused`) or your media keys.
- **Approval click-to-answer / auto-pause on Approvals.** Scope is Question +
  Notification, matching the existing `engage` qualifying kinds.
- **Multi-session targeting fix.** Same daemon-wide-cache caveat as Quick Replies;
  `engage_hwnd` targets whatever was foreground when the question fired. Out of scope.

---

## 1. Protocol & hook changes (`crates/protocol`, `crates/hook`)

- Add a `QuestionSpec { question: String, options: Vec<QuestionOption>, multi_select: bool }`.
- Add `Request.questions: Vec<QuestionSpec>` (`#[serde(default)]`). The hook fills it
  from the full `tool_input.questions[]` array (currently only `questions[0]` is read).
- Keep `Request.summary` / `Request.options` derived from `questions[0]` for
  back-compat rendering (older frames without `questions` still render the first
  question the old way).
- `parse_hook_input` reads `multiSelect` per question (default false) and maps all
  questions. Pure → unit-tested (round-trip, defaulting, multi/single detection).

## 2. Answer command (daemon: `presenter.rs` / `foreground`)

- New Tauri command (sibling of `engage_alert`), e.g. `answer_question(payload)`, that:
  1. reads `engage_hwnd`; bail (do nothing → normal defer) if it isn't `Code.exe`;
  2. `SetForegroundWindow(target)`;
  3. `SendInput` the keystroke sequence for the payload (single digit / toggle-set +
     submit / multi-question macro);
  4. returns so the frontend can then defer+hide the box.
- Keystroke building is a **pure function** (answer selection → key sequence) so it's
  unit-testable; the actual `SendInput` is the untestable Win32 glue (manual verify).
- Exact sequences (digit vs digit+Enter; multi-select submit key; inter-question
  settle delay) are **filled in from the live spike**, not guessed.

## 3. Auto-pause / resume state machine (daemon)

- On box appearance for a qualifying kind, if `pause_on_alert` && !`game_mode` and the
  current SMTC session is `Playing`: pause it, set `AppState.auto_paused = true`
  (+ remember the session so resume targets the same one; respect
  `keep_spotify_playing`).
- On decision:
  - **Ignored** (auto-dismiss → `Ask` with no user engage) and `auto_paused` still set
    → resume the session, clear `auto_paused`.
  - **Answered / OK** → leave paused; run exit-fullscreen as today; clear `auto_paused`
    (no auto-resume either way once engaged).
- Manual pause/play button → toggle session, clear `auto_paused`.
- The pause/resume decision logic is a **pure function** over (kind, config, session
  state, dismissal reason) → unit-tested; SMTC calls are the untestable glue.

## 4. Frontend (`app/src`)

- `render.ts`: question option cards get click handlers.
  - **Single-select:** click → `answer_question({index})` → then `onDecision("ask")`.
  - **Multi-select:** cards toggle a local selection set (checkmark styling); a
    **Submit** button fires `answer_question({indices})` → defer.
  - **Multi-question:** the box walks `questions[]` locally, collecting answers; a
    final **Send** fires the whole set. Re-render per question; a small progress hint
    ("1 of 3").
- A **pause/play** control on the box (Question/Notification) → `toggle_media` command.
- Fallback: if click-to-answer is disabled (setting off) or the mode is unsupported,
  cards are display-only and the OK button defers (today's behavior). Vitest covers
  the rendering branches and the local multi-question/ multi-select state.

## 5. Settings (`classify::Config`, tray panel Media drawer)

- New `answer_from_box: bool` (default TBD in review; likely `true`).
- `pause_on_alert` semantics documented as "auto-pause on appearance + resume on
  ignore". `game_mode` still master-suppresses pause + exit-fullscreen.
- snake_case in `config.toml` / `set_setting`; camelCase in `get_settings` / frontend.

## 6. The live keystroke spike (gates the best-effort tiers)

Before building multi-select / multi-question, run a manual live-fire session with
the user against a **real** `AskUserQuestion`:

- single-select: does a bare digit commit, or is digit+Enter needed? does a trailing
  Enter leak into chat?
- multi-select: exact toggle keys and the "Submit answers" commit keystroke;
- multi-question: how the terminal advances between questions and the settle delay
  needed for a reliable replay.

Lock the sequences into the pure keystroke builder. If a mode proves unreliable, it
**falls back to defer** rather than shipping a guess.

## Testing

- `cargo test` — protocol round-trip/defaulting; `parse_hook_input` multi/single &
  multiSelect; keystroke-builder pure fn; pause/resume state-machine pure fn.
- `cd app && npx vitest run` — card click branches, multi-select toggle state,
  multi-question local walk, fallback-to-defer rendering.
- `npx tsc --noEmit`.
- Manual (per CLAUDE.md): `SendInput` selection against real pickers, SMTC
  pause/resume, and the full spike. Build with `npx tauri build --no-bundle`.
