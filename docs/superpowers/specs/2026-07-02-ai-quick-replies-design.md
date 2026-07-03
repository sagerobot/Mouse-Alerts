# AI Quick Replies — Design

**Date:** 2026-07-02
**Status:** Approved (pending implementation plan)

## Summary

Add **AI-generated reply suggestions** to the quick-reply palette. At the end of
every Claude Code turn, the daemon sends the last two exchanges of the
conversation to a local LLM (LM Studio by default; any OpenAI-compatible
endpoint, including Ollama and Gemini, via config) and caches up to 4 suggested
replies. When the user presses MB5, the palette shows the rule-based replies
instantly — exactly as today — with an **AI suggestions** section beneath them.
If generation is still running when the palette opens, the AI section pops in
live when it completes. AI failure of any kind is invisible: the palette
degrades to today's rules-only behavior.

This feature also **fixes the multi-session quick-reply bug** (the 1.0-roadmap
item): the daemon-wide `last_message` cache becomes a per-project cache, and the
MB5 path resolves *which* project's VS Code window is focused, so two
simultaneous Claude sessions each get their own replies and suggestions.

Rules stay primary because they are instant and reliable; the AI section exists
for replies more nuanced than canned text can cover. Generation is pre-emptive
(at turn end, not at MB5 press) because the seconds between Claude finishing
and the user reaching for the mouse absorb the model's latency.

## UX flow

1. Claude finishes a turn → Stop hook fires → daemon caches the last message
   (as today) and kicks off background generation for that project.
2. User presses MB5 over VS Code → palette opens instantly with rule-based
   replies; AI suggestions render below them if ready, or appear live when the
   in-flight generation completes (palette re-measures and grows).
3. Clicking an AI suggestion behaves identically to clicking a canned reply:
   palette closes, focus restores, text + Enter typed into the terminal.
4. LM Studio closed / model missing / timeout / garbage output → no AI section,
   no error UI. The palette is never blocked and never shows an error.

## Architecture

### New crate: `crates/suggest`

The LLM client. Public surface (approximate):

- `generate(cfg, exchanges, rule_replies) -> Result<Vec<String>>` — builds the
  prompt, POSTs OpenAI-compatible `/chat/completions` (`reqwest`), parses the
  reply through the tolerant parser.
- `list_models(cfg) -> Result<Vec<String>>` — `GET /v1/models` (model picker +
  Test connection).
- `judge(cfg, scenario_results) -> Result<JudgeVerdict>` — benchmark-only
  scoring call (see *Benchmark*).

Prompt-building and response-parsing are pure functions, unit-tested without a
server (same pure-core/glue-shell split as `crates/foreground`).

### Hook + protocol: `recent_messages`

`protocol::Request` gains `recent_messages: Vec<RecentMessage>`
(`{ role: "user"|"assistant", text: String }`, serde default = empty), so old
hook ↔ new daemon and vice versa stay wire-compatible — the same trick
`last_message` used. The hook walks `transcript_path` backwards collecting up
to 2 user + 2 assistant messages (the "last two exchanges"), each truncated to
~2,000 chars keeping the newest end. `last_message` is kept and populated as
today (rules and older daemons still use it).

### Per-project turn cache (multi-session fix)

`AppState.last_message: Mutex<String>` is replaced by
`Mutex<HashMap<String /* project */, TurnCache>>` where:

```rust
struct TurnCache {
    last_message: String,        // for rule matching (as today, now per-project)
    recent_messages: Vec<RecentMessage>,
    turn: u64,                   // bumped on every Stop for this project
    ai_replies: Option<Vec<String>>, // None = not ready / failed / disabled
    abort: Option<AbortHandle>,  // in-flight generation for this project
}
```

- Capacity: 8 projects, evicting the oldest-updated entry. No config.
- The cache map + staleness/eviction logic live in a plain module with no
  Tauri types, so it is directly unit-testable.

**Write path (Stop request):** bump `turn`, store message fields, clear
`ai_replies`, abort any in-flight generation for this project, spawn a new
generation task tagged `(project, turn)`. The task stores its result only if
the tag still matches (stale results dropped), and never writes on failure.

**Read path (MB5 press):** the mouse hook already captures the foreground VS
Code hwnd. A new pure function in `crates/foreground` matches the window title
against the cached project names (VS Code titles contain the workspace folder
name — the same fact `find_project_vscode_window` uses, in reverse):

- Exactly one cached project matches the title → use that project's cache.
- No match or ambiguous → fall back to the most-recently-updated entry, i.e.
  exactly today's behavior. Worst case is never worse than current.

**Live pop-in:** when a generation task completes and the palette is visible
(`PALETTE_VISIBLE`) *and* showing the same project, the daemon emits
`ma://palette-ai` with the suggestions; `palette.ts` appends the AI section and
re-measures/resizes via the existing `palette_ready` sizing path. Clicking an
AI reply goes through the existing `pick_reply` command.

### What does not change

Pipe framing, rule resolution (`resolve_quick_replies` just receives the right
`last_message` now), palette focus model (non-focusing window), `type_text`,
the Question-alert `answer_target` path. With AI disabled or failing, behavior
is byte-for-byte today's.

## Config (`classify::Config`)

```toml
[quick_reply.ai]
enabled  = false                        # off by default: dead weight without a server
base_url = "http://localhost:1234/v1"   # LM Studio; Ollama = http://localhost:11434/v1
model    = ""                           # empty = first entry from GET /v1/models
api_key  = ""                           # optional; sent as Bearer when non-empty

[quick_reply.judge]                     # benchmark-only; empty = judging unavailable
base_url = ""                           # e.g. Gemini's OpenAI-compatible endpoint
model    = ""                           # e.g. gemini-2.5-flash
api_key  = ""
```

- Fixed constants, deliberately not configurable: 4 suggestions max, 15 s
  request timeout, 2 exchanges of context, ~2,000 chars per message,
  temperature 0.4, `max_tokens` ~1,200.
- Empty `model` resolves via `GET /v1/models` (first entry) — zero-typing for
  LM Studio, which JIT-loads whatever the request names. Non-empty pins the
  model (required for Gemini).
- API keys are stored plaintext in `config.toml` like every other setting
  (per-user file in `%APPDATA%`); accepted trade-off, worth one line in docs.
- Casing convention as ever: snake_case in TOML/`set_setting`, camelCase in
  `get_settings` JSON / frontend.

## Settings UI (Quick Replies drawer → AI suggestions card)

- **Enable toggle**; fields grey out when off (same pattern as game mode's
  master switch).
- **Base URL** field, **model picker** (dropdown populated from `/v1/models`
  on drawer open / refresh icon, first entry labeled "(auto — first
  available)", with an "edit manually" affordance for free-text — the Gemini
  case), **API key** (password field).
- **Test connection** button → pings `/v1/models`, shows inline
  "✓ connected — N models, using X" or the raw error. Plays the same role the
  hook-status indicator plays in the General drawer.
- **Judge endpoint** fields (base URL / model / key) in a collapsed "Judging"
  sub-row.

### Benchmark

A **Benchmark models** button with checkboxes over the installed-model list.
Per ticked model, run sequentially (models share VRAM):

1. Run the **real suggestion pipeline** (same prompt, same parser) over a
   compiled-in suite of **5 canned scenarios** modeled on the user's real
   workflows (numbered-option AskUserQuestion, plan-approval gate, spec-review
   ask, "found the bug — fix it?" report, completion summary), plus the latest
   real cached exchange as scenario 6 when present.
2. First call is **cold** (includes LM Studio JIT model load), remaining suite
   runs **warm**. Daily use is warm; cold ≈ first alert after a reboot.
3. If judging is enabled (checkbox, requires judge config), **one** judge call
   per model scores its scenario outputs 0–10 (criteria: would a developer
   actually click one of these — relevance, brevity, option coverage) plus a
   one-line verdict.
4. Render a **result card** per model: warm latency (green < ~2 s, amber
   < ~5 s, red beyond — framed against the 15 s live-path timeout), cold
   latency, avg judge score + verdict (when judged), and the raw suggestions
   (the judge advises; the user decides). A **use this** button sets the model
   picker.

Benchmark results are ephemeral (gone when the drawer closes): no persisted
history, no automatic winner-picking, no scenario editor (scenarios are
compiled in; if one ages badly, edit the code). Errors on the benchmark ARE
shown per-card — the benchmark and Test connection are the two designated
places where AI errors are visible.

## Prompt design & output contract

System prompt + the two exchanges as user content:

- **Role:** "You suggest replies a developer could click to send to their AI
  coding agent in a terminal. Suggest up to 4."
- **Shape rules:** each ≤ ~80 chars, terminal-ready (no markdown), and the set
  diverse in intent — roughly one affirm/proceed, one redirect/decline, one
  answering the specific question asked, one follow-up/refinement. Explicitly
  prompt against four flavors of "sounds good".
- **Workflow literacy:** 2–3 compact few-shot examples drawn from real
  patterns — numbered-options question (replies pick options: "2", "1 but skip
  the refactor"), plan-approval gate ("approved, use subagents", "revise
  section 2 first"), completion report ("commit it", "run the tests first").
- **Dedup:** the rule-based replies already matched for this message are
  passed in with "don't duplicate these".

**Output contract:** prompted bare JSON array of strings + tolerant parser —
no server-specific structured-output modes (LM Studio, Ollama and Gemini each
have different ones; prompting works identically on all three). The parser:
strip ```json fences, strip `<think>…</think>` blocks (reasoning models), take
the **first JSON array** anywhere in the text, then enforce in code: drop
non-strings/empties, truncate to 80 chars, dedupe, cap at 4. Malformed/empty
after parsing = generation failure (no AI section, logged).

The judge prompt follows the same pattern: demands a JSON object
(per-scenario scores + verdict string), parsed with the same tolerance.

## Error handling

- **Invisible failure, always** (live path): server unreachable, timeout
  (15 s), HTTP error, model-not-found, unparseable output → no AI section,
  rules-only palette, one line in the daemon log. No retries — the next turn
  is a natural retry. Failures never write to the cache.
- **Staleness:** results tagged `(project, turn)`; mismatches dropped. A new
  Stop for a project aborts its superseded in-flight task via the stored
  `AbortHandle`.
- **Game mode suppresses generation** (approved): inference shares the GPU
  with games; `game_mode` already means "don't touch anything while I play".
  Rule-based replies still work in game mode.
- **Hygiene:** API keys never logged (log status/endpoint, never headers).

## Testing

Unit-tested (pure logic):

- `suggest`: prompt builder (truncation, dedup-list inclusion, few-shots) and
  the tolerant parser (fences, think-blocks, array-in-prose, non-strings,
  over-length, dupes, garbage); judge-response parser likewise.
- `suggest` HTTP client: `generate()`/`list_models()` against a mock server
  (**`wiremock`** dev-dependency — the one new dev-dep): happy path, 4xx/5xx,
  connection refused, malformed body.
- `classify`: `[quick_reply.ai]` + `[quick_reply.judge]` defaults + TOML
  round-trip.
- `foreground`: title→project matcher (unique / ambiguous→fallback / no match /
  case-insensitivity).
- Turn cache module: staleness rejection, per-project isolation, abort-handle
  replacement, 8-entry eviction.
- `hook` + `protocol`: transcript walk-back over JSONL fixtures (2 exchanges,
  truncation); `recent_messages` serde-default compatibility both directions.
- Frontend (Vitest): AI section render + `ma://palette-ai` pop-in
  (append/re-measure); settings card (dropdown from mocked `/v1/models`,
  benchmark cards, judge scores, greying when disabled/game mode).

Verified by running (real-world glue, per repo rule): end-to-end with LM
Studio loaded; live pop-in with the palette open; real benchmark across
installed models; Gemini-as-judge; game-mode suppression.
`scripts/trigger-alert.ps1` grows an optional context parameter to inject a
realistic Stop (with `recent_messages`) without a real Claude turn.

Implementation follows the superpowers TDD skill task-by-task.

## Limitations & non-goals

- **Judge is benchmark-only.** The live MB5 path never calls a frontier model
  (latency + privacy).
- **No persisted benchmark history / scenario editor / auto-scoring.**
- **Title-based project matching is heuristic:** ambiguous titles fall back to
  most-recent-turn behavior (today's semantics). Refinable later if it bites.
- **Plaintext API keys in `config.toml`** (documented).
- **Context is capped** at 2 exchanges / ~2k chars per message; long pasted
  logs get truncated from the old end.
- Generation quality depends on the local model; the benchmark exists so the
  user can pick empirically rather than by folklore.
