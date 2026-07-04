# Deterministic numbered-option replies — design

**Date:** 2026-07-03
**Status:** approved

## Problem

When Claude's last message presents a numbered menu ("1. Merge back to main
locally ... 4. Discard this work"), the Quick Replies palette should offer those
options as replies. Today nothing guarantees it: the AI suggestion prompt asks
the model to pick numbered options when present (with a few-shot), but a small
local model regularly ignores it — a real session showed four generic AI
suggestions floating next to a visible 1-4 menu. The rule-based side
(`classify::resolve_quick_replies`) only does substring matching and never looks
at numbered options at all.

## Decision

Extract numbered options **deterministically** from Claude's last message and
serve them as ordinary quick replies — no LLM in the loop. Clicking one types
the full option line (e.g. `1. Merge back to main locally` + Enter): unambiguous
in the transcript, and consistent with the palette's show-what-you-type
behavior. (Alternative rejected: typing the bare number — label and typed text
would diverge, and a bare "1" is ambiguous if the conversation moved on.)

## Architecture

Everything lives in `crates/classify`; **no files outside it change**.

A new pure function:

```rust
pub fn extract_numbered_options(last_message: &str) -> Vec<String>
```

merged into the existing `resolve_quick_replies(last_message, qr)`:

1. extracted options first,
2. then substring-rule matches (deduped against the options, exact string
   equality as the existing rule-union dedup does),
3. the Default set only when there are neither options nor rule matches
   ("options on top, defaults suppressed").

Because every consumer already calls `resolve_quick_replies`, this placement
gives the rest for free:

- the palette (MB5) renders options as normal reply buttons, options first;
- `presenter.rs` passes `resolve_quick_replies` output to `suggest::generate`
  as `rule_replies`, so extracted options automatically join the AI prompt's
  "already on screen" hint AND the near-duplicate exclude filter — the AI
  section cannot parrot the menu.

Alternatives rejected: a dedicated palette section (new payload plumbing
through palette.rs/palette.ts for no user-visible gain — the approved mockup
shows options as ordinary buttons); extraction at MB5-press time in the Tauri
layer (the AI-generation path would not see the options).

## Extraction rules

- Strip fenced code blocks first (lines between ``` fences, the fence lines
  included), so numbered lines in code never leak in. An unclosed fence drops
  the rest of the message.
- An option line matches: optional leading whitespace, a 1-2 digit number, `.`
  or `)`, at least one space, then non-empty text.
- Group consecutive option lines into contiguous blocks; any non-matching line
  (including a blank line) ends a block. A block is **valid** when it has
  **>= 2 items, numbered sequentially starting at 1**; invalid blocks — a lone
  "1.", diff/line-number noise, 3-5-7 accidents, a list starting at 2 — are
  ignored.
- Take the **last valid block** — options come at the end of a message, so a
  final menu beats an earlier numbered list ("here's what I did: 1. ... 2.
  ..."), while a trailing invalid fragment (e.g. the tail of a menu split by a
  wrapped line) never shadows a valid menu above it.
- Each extracted reply is the full trimmed line ("N. text" / "N) text" as
  written), truncated to 80 chars (no ellipsis), at most 9 options.

Finding nothing = today's behavior exactly. No config toggle (YAGNI: the
sequential-from-1, >= 2-items, last-block, fence-stripped guards make false
positives rare; a toggle can be added if a real message fools it).

## Edge cases

- Options with wrapped continuation lines: only the first physical line of an
  item is captured, and the wrap splits the menu into blocks — e.g. items 1-2,
  a continuation line, items 3-4 yields blocks [1,2] (valid) and [3,4]
  (invalid, starts at 3), so the palette serves options 1-2. A partial menu
  beats none; menus that matter are one line per option.
- Windows line endings: lines are trimmed, so trailing `\r` never reaches the
  reply text.
- The 80-char truncation may cut a long option mid-word; the typed reply still
  starts with "N." so Claude resolves it by number.

## Testing

Pure-function tests in `crates/classify`:

- happy path: a 4-option `N.` menu extracts all four full lines;
- `N)` style works;
- code-fence immunity (numbered lines inside ``` are ignored; unclosed fence);
- last-valid-block-wins over an earlier numbered list, and a valid block wins
  over a later invalid fragment (the wrapped-menu case);
- rejection: lone item, non-sequential, not-starting-at-1;
- 80-char truncation and the 9-option cap;
- `resolve_quick_replies` merge order: options before rule matches, exact-dup
  rule responses dropped, Default set suppressed when options exist, Default
  still served when neither options nor rules match (existing tests keep
  passing).

The AI-exclusion side needs no new test: extracted options travel as
`rule_replies`, whose near-duplicate filtering is already covered by the dedup
cycle's tests.

Real-world check: `scripts/trigger-alert.ps1 -Kind notification -LastMessage
"Which option?`n1. Merge`n2. PR`n3. Keep`n4. Discard"` then MB5 over VS Code.
