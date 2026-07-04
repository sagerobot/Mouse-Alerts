# First-person, ask-first notification summary — design

**Date:** 2026-07-03
**Status:** approved

## Problem

The AI-generated one-line summary shown in the Notification alert box reads like a
detached third person narrating the conversation ("Asking whether to commit...",
"Plan written - asking for review"). Three concrete complaints:

1. **Narrator voice.** The summary describes Claude from the outside instead of
   sounding like Claude (or neutral). The narration layer feels strange inside a box
   that is already Claude talking to the user.
2. **Inconsistent content.** Sometimes it summarizes what the *user* said or wanted;
   sometimes it's the actionable ask. The user wants priming: a short line that gets
   their head in the right place for the real message.
3. **Buried ask.** When the turn ends in a question, the question can land at the end
   of the 90-char line where a glance misses it.

Root cause: the summary instruction and all three few-shots in `SYSTEM_PROMPT`
(`crates/suggest/src/prompt.rs`) model exactly this narrator voice. A small local
model must perform a perspective *transformation* (Claude's words → third-person
description), which it does clumsily.

## Decision

Rewrite the summary rules and few-shots to **Claude first-person, ask-first**. The
summary becomes a compressed version of the agent's last message in the agent's own
voice — compression in the same voice, the easiest job for a small model, with no
perspective transformation to get wrong. Questions and status reports collapse into
one rule ("say it shorter") with no special-casing.

Alternatives considered: neutral imperative framed as the user's next decision
(strongest do-this priming, but awkward on status-only turns and still requires the
transformation step); neutral notification-headline style (safe but flat, least
priming). Rejected in favor of first-person.

## Change

Only `SYSTEM_PROMPT` in `crates/suggest/src/prompt.rs` changes. The `replies` rules,
`build_user_prompt`, parsing, benchmark scenarios, and judge prompts are untouched.
The output contract (`{"summary", "replies"}`) is identical, so nothing downstream
moves (presenter, TurnStore cache, `ma://alert-summary` event, benchmark window).

### New summary instruction

Replaces the current two-line `"summary"` bullet:

> - "summary": ONE line (at most 90 characters) in the agent's own first-person
>   voice — the agent's last message, compressed, as if the agent said it shorter.
>   NEVER narrate in third person ("Asking whether...", "The agent wants...").
>   If the agent asked something, LEAD with the ask as a question, then the key
>   context. If nothing was asked, state the result plainly. Summarize the agent's
>   message, never the user's request. Plain text, no markdown.

### Few-shots

Same three scenarios with rewritten summaries, plus a new fourth status-only example
(every Stop-hook turn is not a question, and the current few-shots are all
questions):

| Scenario | Old summary | New summary |
|---|---|---|
| numbered options | "Asking which approach: subagent-driven or inline execution" | "Which approach — subagent-driven or inline execution?" |
| plan written | "Plan written - asking for review before starting" | "Plan's written — does it look right before I start?" |
| tests pass | "All tests pass - asking whether to commit" | "Commit? All 42 tests pass." |
| status-only (new) | — | "Done — Ctrl+K opens search, tests pass, README updated." |

The new fourth few-shot uses a completion-report input with no trailing question and
replies such as "commit it" / "show me the diff" / "add it to the changelog" /
"undo that", preserving the reply-diversity teaching.

## Testing

- Existing prompt tests pin the JSON contract, not prose — they still pass.
- Add one test asserting the few-shot summaries contain no third-person narrator
  markers (e.g. no summary starts with "Asking"), so a future edit can't quietly
  regress the voice.
- Real-world verification via the AI benchmark window and
  `scripts/trigger-alert.ps1 -Kind notification -LastMessage ...`.

## Risk

Small models may over-compress a question ("Commit?" with no context). Mitigated by
the "then the key context" clause and few-shots that all show ask + context.
