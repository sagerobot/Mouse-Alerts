# AI Notification Summary — Design

**Date:** 2026-07-03
**Status:** Approved (brainstorm), awaiting implementation plan

## What

Add an AI-generated one-line summary of Claude's last message to **Notification**
alerts (the Stop-hook "Claude is waiting for you" box), so the user can judge at
a glance whether the turn is worth engaging with — without leaving fullscreen
video or reading the terminal.

**Scope is Notifications only.** Approval alerts already carry Claude's own
`description` of the tool call; Question alerts already show the question text.
Neither gets a summary.

## Why

The Notification box today is headline-only: `summary = "Claude is waiting for
you"`, empty `detail` (`crates/hook/src/main.rs`, `stop_notification`). The
daemon already caches Claude's last message and recent exchanges per turn for
the Quick Replies palette, and already runs one background LLM call per turn.
A summary rides that existing machinery at zero added model traffic.

## Decisions made during brainstorm

| Question | Decision |
|---|---|
| Placement | Detail line **under** the headline; headline text unchanged |
| Fallback when no summary | None — today's headline-only box, pixel-identical |
| Gating | Rides `[quick_reply.ai].enabled` + `game_mode` off; **zero new config keys** |
| Generation | **Piggyback** on the existing per-turn suggestion call (one LLM request returns replies **and** summary) — a separate call would double traffic against a serializing local server and slow the palette |

## Generation & data flow

### Output contract change (`crates/suggest`)

The system prompt asks for a JSON **object** instead of a bare array:

```json
{"summary": "Refactor done — asking whether to commit",
 "replies": ["commit it", "show me the diff", "not yet", "run the full suite first"]}
```

Few-shot examples in `prompt.rs` are updated to the object shape.

New parser `parse_generation(raw) -> Generation`:

```rust
pub struct Generation {
    pub summary: Option<String>,
    pub replies: Vec<String>,
}
```

Tolerance ladder:

1. First parseable JSON **object** containing a `replies` array → summary + replies.
2. Else fall back to the existing `parse_suggestions` array scan → replies only,
   `summary: None`. (A weak model that ignores the object contract and emits a
   bare array still works.)

The summary gets the same hygiene as replies: `<think>`-stripping, control-char
flattening to one line, hard cap 100 chars. Reply handling (dedup, 80-char cap,
max 4) is unchanged.

`suggest::generate` returns `Generation` and errs only when **both** fields are
empty (today it errs when the reply list is empty).

Benchmark note: the existing `parse_suggestions` scanner finds the `replies`
array *inside* the new object output, so the benchmark keeps working without
changes. Teaching the benchmark/judge about summaries is **out of scope**.

### Live path (`app/src-tauri/src/presenter.rs`)

`spawn_suggestion_generation`'s `Ok` arm delivers to both consumers:

- `palette::ai_ready(app, project, turn, replies)` — unchanged.
- New: store the summary on the turn's `TurnStore` entry, then
  `alert_summary_ready(app, project, turn, summary)` — emits an event to the
  alert webview **iff** the currently showing alert is a Notification for the
  same project **and** turn.

### Why the summary is cached in `TurnStore`

Alerts serialize on a semaphore, so a Notification can appear **after** its
summary already generated (it queued behind another box). Both directions are
covered:

- **Box opens late:** on creation, the presenter reads the cached summary for
  the box's project/turn and includes it in the initial payload.
- **Summary lands late:** the `ma://alert-summary` event updates the visible box.

The existing per-turn abort logic (a new turn cancels the stale generation)
covers the summary for free, and the MB5 retry (`8af7416`) regenerates it too.

## Alert-box UX (`app/src/render.ts` + presenter payload)

### The layout-shift problem

The box appears at the cursor, so the OK button starts under the pointer. A
summary inserted at t≈1–2 s would shift OK exactly when the user may be about
to click it. Therefore: **never insert — reserve.**

- When the box is a Notification **and** a summary is expected (AI enabled,
  game mode off, the turn has conversation context — all known at creation
  time), render a **reserved summary slot** from the start: fixed height of
  two text lines, subtle three-dot shimmer. OK never moves.
- When the summary arrives (cached at creation, or via `ma://alert-summary`),
  the shimmer cross-fades to the text, clamped to 2 lines with ellipsis.
  `reduce_motion` skips the animation.
- Failure handling is frontend-driven: the box starts a 16 s timer at creation
  (one second past the 15 s live-path HTTP timeout) and, if no summary arrived,
  fades the shimmer out — the slot keeps its reserved height, so the OK button
  never moves, not even on failure. No failure event is added — the daemon's
  error arm keeps logging to stderr only. A shimmer disappearing is not an
  error message — the silent-failure ethos holds (the live path never surfaces
  an error).
- When no summary is expected, no slot: today's box, pixel-identical.

## Error handling & edge cases

- **Multi-session:** the event carries project + turn; the box accepts only a
  summary matching the project/turn it was created for.
- **Box closed / notification suppressed** (`suppress_on_background_tasks`):
  the event no-ops. Generation still ran — the palette still uses the replies.
- **Summary-only output** (empty replies, non-empty summary): usable; the
  palette gets no AI section, the box gets its summary.
- **Endpoint down / bad model / parse garbage:** existing behavior — stderr log
  only, box shows headline (slot collapses).

## Testing

- **Rust unit (`crates/suggest`):** `parse_generation` ladder — object →
  summary+replies; bare array → replies-only; garbage → error; summary
  flattening + 100-char cap; prompt contains the object contract.
- **Vitest (`app/src`):** slot renders only when expected; event swaps shimmer
  → text; mismatched project/turn ignored; collapse on failure/timeout;
  `reduce_motion` path.
- **Manual:** `scripts/trigger-alert.ps1 -Kind notification -LastMessage "..."`
  primes the turn cache and exercises the full path including live pop-in.
  Win32 focus/positioning behavior verified by running the app, per repo
  convention.

## Out of scope

- Summaries on Approval or Question alerts.
- Benchmark/judge awareness of the summary field.
- A separate summary model/endpoint or dedicated toggle.
- Any raw-last-message fallback rendering.
