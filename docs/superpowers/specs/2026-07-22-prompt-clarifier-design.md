# Prompt Clarifier — design

2026-07-22. Status: approved by user; phase-0 validation PASSED (see bottom).

## Problem

Rough prompts typed into the Claude Code terminal often omit small decisions the
user would want to make themselves (timer duration, trigger button, which of two
interpretations). A capable target model doesn't need typo/grammar polish, and a
context-poor local model must never *invent* requirements — an enhancer that
hallucinates scope silently redirects the work. What helps is surfacing the open
decisions and letting the user answer them before submitting.

## Feature summary

A mouse-driven clarification pass over the current terminal draft, powered by the
local LLM already configured for AI quick replies:

1. User types a prompt in the Claude Code terminal (VS Code), does **not** press
   Enter, presses **MB5 → "✨ Enhance prompt…"** (new palette row).
2. Daemon captures the draft, asks the local model for up to `max_questions`
   *vague points*, each with 2–6 candidate answers.
3. A small **Q&A window** at the cursor walks the user through the points, one
   card at a time (option buttons + free-text + Skip; Esc cancels all).
4. The answers are **appended** to the draft as a `Clarifications:` block — the
   user's raw text is never rewritten. Nothing is auto-submitted.
5. The palette offers **Undo enhance** (exact backspace replay) until used or
   superseded.

The local model proposes; only the user decides. Skipped/cancelled questions
contribute nothing.

## Capture mechanism (the crux)

Claude Code's documented `Esc Esc` behavior: with text in the input, it clears
the draft **and saves it to history**, and `Up` recalls it. History is
`~/.claude/history.jsonl` — one JSON object per line: `display` (the typed text,
with `[Image #N]` / `[Pasted text #N]` chips inline), `pastedContents`,
`timestamp`, `project`, `sessionId`.

Capture = palette click → daemon focuses the captured VS Code hwnd (click gives
us the SetForegroundWindow privilege) → sends `Esc Esc` then `Up` → the input is
visually unchanged, and the draft text is now readable from the tail of
`history.jsonl` (matched by project + timestamp ≥ trigger time, with a short
poll/timeout).

Rejected alternatives:

- **Ctrl+G external-editor hijack** (round-trips the draft through `$EDITOR`):
  Claude Code auto-detects installed IDEs and ignores `$EDITOR`/`$VISUAL`
  (anthropics/claude-code#18990) — on this machine it would open VS Code itself.
- **Full LLM rewrite of the prompt**: a small model restating the user's words
  risks dropping nuance, forces a full proofread every time, and requires
  clear+retype, which is exactly what breaks image chips.
- **Clipboard/terminal-buffer scraping**: no selection of the input is possible
  via keyboard; kill/yank shortcuts use an internal paste history, not the
  clipboard.

## Images

Pasted images appear inline as `[Image #N]` chips and are cached on disk per
session (`~/.claude/image-cache/<sessionId>/N.png`). Because the merge is
append-only, the draft (and its chips) is never deleted or retyped; the only
image risk is whether the `Esc Esc` → `Up` round-trip restores chips (phase 0
question 2). Fallback if it doesn't: after capture, if `display` contains
`[Image`, the Q&A window warns "images may need re-pasting" before proceeding.

## Merge & undo

- Append via the existing `foreground::type_text` (SetForegroundWindow + Unicode
  SendInput), extended: `\n` is sent as a literal **`\` + Enter** (Claude Code's
  "quick escape" newline, works in all terminals; `Ctrl+J` is intercepted by VS
  Code's toggle-panel keybinding — phase 0). The trailing `\` makes Enter a
  continuation, so nothing auto-submits. Appended shape:

  ```
  <blank line>
  Clarifications: timer = 30s; trigger = MB4; fullscreen only.
  ```

  Skipped questions are omitted. Zero answered questions → nothing typed.
- No Enter is ever sent; the user reviews and submits.
- **Undo** = send exactly as many Backspaces as UTF-16 units/newlines appended
  (the appended text is ASCII-ish daemon-built content, so backspace-per-unit is
  exact). Never touches the user's original text or images. Offered as a palette
  row only while valid: cleared on use, on the project's next Stop turn, or on a
  subsequent enhance.

## Q&A window

New Tauri window (pattern: `palette.rs`/`ai-window.ts` siblings):

- `app/src-tauri/src/enhance.rs` — window lifecycle, capture orchestration,
  history tail, LLM call, answer collection, type-back, undo state (in
  `AppState`).
- `app/src/enhance.ts` + CSS — card UI: vague point, 2–6 option buttons,
  free-text input, **Skip**, progress ("2 of 4"), Esc = cancel everything
  (draft untouched). Focusing window (it has a text input), placed at cursor,
  auto-close on completion. Neon card styling to match the panel.
- States: capturing → thinking (shimmer) → cards → done/cancelled;
  "Nothing vague found ✓" terminal state when the model returns no points.

## LLM contract

- `crates/suggest` gains a prompt builder + parser (pure, unit-tested):
  input = the draft text ALONE — conversation context is deliberately NOT sent.
  (Amended 2026-07-22 after live testing: on qwen3-vl-8b the identical draft
  yields two good points bare but a consistent `[]` once a few long
  recent-exchange messages are attached — the small model anchors on context
  and goes silent. `build_enhance_prompt` keeps an exchanges parameter for a
  future stronger model.) Output = strict JSON
  `[{ "point": "...", "options": ["..", ".."] }]`, 2–6 options, capped at
  `max_questions` (default 4). Any parse failure ⇒ empty list ⇒ "nothing found"
  — the live path never surfaces an error (house style; details to stderr).
- System prompt hard rules: only simple, concretely decidable omissions the
  *user* would want to decide; never restate style preferences; never invent
  requirements; options must be short noun/value phrases.
- Reuses the `[quick_reply.ai]` endpoint/model. Runs on the user's explicit
  click, so it is **not** suppressed by `game_mode` (unlike background
  generation).

## Config

`classify::Config`: new `[quick_reply.enhance]` → `EnhanceConfig`
`{ enabled (default false), max_questions (default 4) }`, snake_case in
`config.toml`, camelCase in `get_settings` JSON. Toggle lives in the Quick
Replies settings page; palette row shows only when enabled AND the AI endpoint
is configured.

## Failure handling

Every failure leaves the draft untouched and is stderr-logged only: capture
timeout (no history entry appears) → window shows "couldn't grab the prompt" and
closes; endpoint down/parse failure → "nothing vague found" path; VS Code window
gone at type-back → abort silently (undo state cleared).

## Testing

- Pure logic (prompt build, JSON parse, clarifications-block formatting,
  backspace-count computation, history-entry matching) → Rust unit tests.
- `enhance.ts` card flow → Vitest.
- Win32 keystroke behavior → manual, via phase 0 + `scripts/trigger-alert.ps1`
  style helper if useful.

## Phase 0 — empirical validation (RESULTS, 2026-07-22)

User-assisted test in the real VS Code + Claude Code environment:

1. ✅ `Esc Esc` appends the draft to `history.jsonl` immediately — the partial
   draft appeared as its own entry (with the `[Image #N]` chip inline), 55 s
   before the final submitted entry.
2. ✅ `Up` after `Esc Esc` restores the draft **including a pasted image chip**,
   and the image was actually delivered when the restored draft was later
   submitted — the chip re-binds, not just re-renders.
3. ❌ `Ctrl+J` never reaches the terminal — VS Code's default toggle-panel
   keybinding intercepts it. **Resolution:** newlines are typed as literal
   `\` + Enter (documented works-in-all-terminals quick escape); mechanically
   identical to what `type_text` already sends for palette replies.
