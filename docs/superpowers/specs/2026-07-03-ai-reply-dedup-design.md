# Guaranteed AI-vs-rule reply dedup — design

**Date:** 2026-07-03
**Status:** approved

## Problem

AI-suggested palette replies are sometimes the same — or practically the same
("Sounds good" vs "Sounds good!") — as the rule-based canned replies already on
screen, wasting palette slots. The only defense today is prompt-level:
`build_user_prompt` (crates/suggest/src/prompt.rs) appends "Do not duplicate
them: [...]". The small local models this feature targets regularly ignore or
trivially dodge that instruction. There is no code-level filter: `clean_replies`
(crates/suggest/src/parse.rs) dedupes AI replies against *each other*
(case-insensitively) but never against the rule set.

## Decision

Belt and suspenders:

1. **Code filter (the guarantee):** unconditional, model-independent dedup of AI
   replies against the rule replies, in `crates/suggest`, applied during parsing
   *before* the cap-at-4 so dropped dupes free slots for remaining candidates.
2. **Tightened prompt hint (the steering):** stronger wording so a cooperative
   model spends all 4 slots on genuinely new replies — value the filter can only
   protect, not create.

Alternatives considered: filter in `presenter.rs` after `generate()` (post-cap,
no backfill, less testable, repeated per future caller); filter in `palette.ts`
at display time (duplicates normalization logic in TS, leaves cached
`ai_replies` polluted, protects only the non-case of editing rules mid-turn);
prompt-only (the current, demonstrably insufficient state). Rejected.

## Filter semantics

Normalize both sides: lowercase, strip every char that is not a letter, digit,
or space (Unicode letters/digits survive; punctuation does not), collapse
whitespace. Tokens are the whitespace-split words of the normalized string.

Drop an AI reply when, for any rule reply:

- the normalized strings are equal, **or**
- either side's token sequence appears as a *contiguous subsequence* of the
  other's, **and** the shorter side has >= 2 tokens.

Examples (rules = ["commit it", "sounds good", "ok"]):

| AI reply | Verdict |
|---|---|
| "Commit it!" | dropped (normalized equal) |
| "Yes, commit it" | dropped (rule contained in AI) |
| "commit it and push" | dropped (rule contained in AI) |
| "commit" | kept (shorter side 1 token) |
| "OK" | dropped (normalized equal to 1-token rule) |
| "look ok to you?" | kept (1-token rule, containment guard) |
| "show me the diff first" | kept |

Containment is token-based, never raw substring, so a rule can never match
inside another word.

The existing case-insensitive self-dedup among AI replies upgrades to this same
normalized-equality comparison (strict improvement: "Commit it!" and "commit it"
from the model currently both survive). Self-dedup stays equality-only —
containment applies only against rule replies.

## Where it lives

- `clean_replies` gains the exclusion logic and runs it before the
  `MAX_REPLIES` cap.
- `parse_suggestions(raw)` and `parse_generation(raw)` gain an
  `exclude: &[String]` parameter (the rule replies; empty slice = no-op).
- `generate()` passes the `rule_replies` it already receives (for the prompt
  hint) into `parse_generation`.
- Other `parse_*` callers (benchmark, tests) pass whatever exclusion list they
  have — typically empty.

No config, no toggle: this is unconditional hygiene. No Tauri-side changes —
presenter, palette, TurnStore untouched.

## Tightened prompt hint

The dedup line in `build_user_prompt` becomes:

> The user already has these canned replies on screen: [...]. Do NOT suggest
> any of them or trivial variants of them (rewording, added filler, punctuation
> or case changes) - each of your replies must offer something these do not.

Still omitted entirely when there are no rule replies, as today.

## Edge cases

- Empty rule list: filter no-op, hint line omitted (unchanged behavior).
- Every AI reply filtered out: empty AI list; the palette already renders
  rules-only when `ai_replies` is empty, so nothing downstream changes.
- Backfill: filtering pre-cap means a model that returns 5+ candidates can
  still fill 4 slots after losing dupes. (The prompt asks for up to 4, so
  usually there is nothing to backfill from — the mechanism costs nothing.)

## Testing

Unit tests on the filter via `parse_suggestions`/`parse_generation` with a
non-empty exclude list:

- normalized-equality drop (case/punctuation variant of a rule)
- containment drops in both directions (rule-in-AI and AI-in-rule)
- 1-token guard: 1-token rule only kills exact matches; 1-token AI reply
  survives containment
- non-matching replies survive unchanged
- pre-cap backfill: 5 candidates, 1 dupe -> 4 survivors
- self-dedup now normalized: "Commit it!" + "commit it" -> one survives
- `build_user_prompt` test asserting the new hint wording (and continued
  omission when rules are empty)

Real-world check: `scripts/trigger-alert.ps1` with `-LastMessage` priming, MB5
over VS Code, confirm no AI suggestion echoes a visible canned reply.
