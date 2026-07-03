# AI suggestions: on-demand regeneration on MB5 (retry-after-failure)

**Date:** 2026-07-03
**Status:** Approved

## Problem

AI suggestion generation is one-shot per turn: it runs once on the Stop hook
(`Presenter::observe`) and is never retried. If that single attempt fails —
e.g. the model benchmark is monopolizing LM Studio and the live 15s timeout
trips — the project's `TurnEntry.ai_replies` stays `None` until the *next*
turn in that project. Every MB5 press until then shows only the generic
rule-based replies, which look identical across projects (diagnosed live
2026-07-03: RTS-Webapp appeared to "share" Mouse Alerts' suggestions).

## Fix

When MB5 opens the palette on an entry that has conversation context but no
AI replies and no generation in flight, kick a fresh background generation.
The result arrives through the existing `palette::ai_ready` →
`ma://palette-ai` pop-in path (the same mechanism that handles "palette
opened before generation finished"), so a transient failure heals on the
next press with zero new frontend work.

## Design

### Retry gate — `TurnStore::ai_retry_context` (new, unit-tested)

```rust
/// If `project`'s entry needs an AI (re)generation — has exchanges, no
/// replies, and no live in-flight task — return what the spawn needs.
pub fn ai_retry_context(&self, project: &str)
    -> Option<(u64, Vec<protocol::RecentMessage>, String)>  // (turn, exchanges, last_message)
```

Returns `Some` iff:

- the entry exists and `recent_messages` is non-empty (AI needs context), and
- `ai_replies.is_none()`, and
- `abort` is `None` **or** `abort.as_ref().unwrap().is_finished()`.

The `is_finished()` check is the load-bearing detail: today a *failed*
generation leaves its finished `AbortHandle` in the entry (`store_ai` only
clears it on success), so gating on `abort.is_none()` would never retry
after failure — the exact case being fixed. `is_finished()` covers success,
error, and panic termination uniformly with no new bookkeeping.

### Shared spawn helper — extracted from `observe`

The generation-spawn block currently inline in `presenter.rs::observe`
(read `[quick_reply.ai]` config + `game_mode`, build `suggest::Endpoint`,
`resolve_quick_replies` for the prompt, `tokio::spawn` the
`suggest::generate` call, `set_abort`, success → `palette::ai_ready`,
failure → stderr) moves to a helper both callers use:

```rust
/// Spawn background AI suggestion generation for (project, turn).
/// No-op when AI is disabled or game_mode is on. Must be called from
/// within a tokio runtime context.
pub fn spawn_suggestion_generation(
    app: &AppHandle, project: String, turn: u64,
    last_message: &str, exchanges: Vec<protocol::RecentMessage>,
)
```

`observe` behavior is unchanged. Call sites:

- `observe` (Stop hook) — as today, after `record_turn`.
- `palette::request_show` (MB5) — after resolving the project, while the
  turns lock is held, call `ai_retry_context`; if `Some`, drop the lock and
  call the helper. Runs after the palette payload is computed; the added
  cost is one `tokio::spawn`, so palette latency is unaffected.

One caveat the helper absorbs: `observe` runs on the pipe server's tokio
runtime; `request_show` is called from the mouse-hook path. The helper uses
`tauri::async_runtime::spawn`'s underlying tokio handle (or
`AppHandle`-scoped runtime) so both call sites are safe; the returned
`AbortHandle` semantics are identical.

### What does NOT change

- Staleness safety: the retry generates for the entry's recorded `turn` id;
  `store_ai`/`ai_ready` already drop results for superseded turns, and the
  project-match check in `ai_ready` still gates the live pop-in.
- Error philosophy: a failed retry logs to stderr only; the palette stays
  rules-only. No error UI.
- Frontend: none. The pop-in path (`ma://palette-ai`, `palette_grow`,
  click-guard) is reused as-is.
- Config: no new settings. Retry respects `ai.enabled` and `game_mode`
  exactly like `observe`.

## Testing

- Unit tests on `ai_retry_context` (in `turn_cache.rs`, tokio tests where a
  real task handle is needed):
  - no entry / empty `recent_messages` → `None`
  - `ai_replies` present → `None`
  - live in-flight task → `None`
  - finished (failed) task's stale handle → `Some`
  - no abort handle, no replies → `Some`
- Existing suites must stay green: `cargo test`, `cd app && npx vitest run`,
  `npx tsc --noEmit`.
- Manual verification: with AI enabled, prime a project via
  `scripts/trigger-alert.ps1` while LM Studio is stopped (generation fails),
  start LM Studio, press MB5 → palette opens rules-only, AI section pops in.
