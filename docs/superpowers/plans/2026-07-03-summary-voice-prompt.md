# First-Person, Ask-First Summary Prompt Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rewrite the AI notification-summary rules and few-shots in `SYSTEM_PROMPT` so the one-line summary speaks in the agent's first-person voice and leads with the ask, instead of narrating in third person.

**Architecture:** Prompt-only change in `crates/suggest/src/prompt.rs`. The `{"summary", "replies"}` output contract, `build_user_prompt`, parsing, benchmark scenarios, and judge prompts are untouched, so nothing downstream (presenter, TurnStore, `ma://alert-summary`, benchmark window) moves. A new unit test pins the voice by scanning the few-shot summaries for narrator markers.

**Tech Stack:** Rust (cargo workspace), plain `cargo test`.

**Spec:** `docs/superpowers/specs/2026-07-03-summary-voice-prompt-design.md`

## Global Constraints

- Summary stays "ONE line (at most 90 characters)" — the alert box reserves a fixed two-line slot.
- Output contract stays exactly `{"summary": "...", "replies": [up to 4 strings]}` — no field changes.
- Em-dashes are fine in `.rs` files (the ASCII-only rule in CLAUDE.md applies to `.ps1` only).
- Reply rules and reply few-shot values keep their diversity teaching (affirm / redirect / answer / follow-up).
- Work happens on the already-created branch `feat/summary-voice-prompt`.

---

### Task 1: Rewrite SYSTEM_PROMPT to first-person, ask-first + regression test

**Files:**
- Modify: `crates/suggest/src/prompt.rs:7-34` (doc comment + `SYSTEM_PROMPT`)
- Test: `crates/suggest/src/prompt.rs` (`mod tests`, after `system_prompt_teaches_the_object_contract`)

**Interfaces:**
- Consumes: `SYSTEM_PROMPT: &str` (existing public const).
- Produces: the same `SYSTEM_PROMPT: &str` — no signature or contract changes; later code relies only on the const existing and the JSON object shape it teaches.

- [ ] **Step 1: Write the failing regression test**

Add to `mod tests` in `crates/suggest/src/prompt.rs`, directly after `system_prompt_teaches_the_object_contract`:

```rust
    #[test]
    fn few_shot_summaries_use_agent_voice_not_narrator() {
        // Extract every summary VALUE from the few-shot example outputs and reject
        // third-person narrator phrasing ("Asking whether...", "The agent wants...").
        // The instruction bullet mentions those markers as negative examples, but it
        // never matches the `"summary": "` extraction pattern, so only few-shot
        // values are scanned.
        let needle = r#""summary": ""#;
        let mut found = 0;
        for line in SYSTEM_PROMPT.lines() {
            let Some(idx) = line.find(needle) else { continue };
            let rest = &line[idx + needle.len()..];
            let summary = &rest[..rest.find('"').expect("unterminated summary in few-shot")];
            found += 1;
            for marker in ["Asking", "asking", "The agent", "the developer"] {
                assert!(
                    !summary.contains(marker),
                    "narrator voice in few-shot summary: {summary:?} (contains {marker:?})"
                );
            }
        }
        // 4 few-shots: numbered-options, plan-gate, tests-pass, status-only.
        assert_eq!(found, 4, "expected 4 few-shot summaries, found {found}");
    }
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test -p suggest few_shot_summaries_use_agent_voice_not_narrator`
Expected: FAIL — the current few-shots contain "Asking"/"asking" (and only 3 summaries exist), e.g. `narrator voice in few-shot summary: "Asking which approach: subagent-driven or inline execution"`.

- [ ] **Step 3: Rewrite the doc comment and SYSTEM_PROMPT**

Replace `crates/suggest/src/prompt.rs` lines 7–34 (the doc comment and the whole `SYSTEM_PROMPT` const) with:

```rust
/// System prompt for the per-turn generation call: reply suggestions for the palette plus a
/// one-line summary for the Notification alert box. The summary speaks in the agent's own
/// first-person voice (compression, not third-person narration) and leads with the ask.
/// Few-shots teach the numbered-options / plan-gate / completion-report patterns from real
/// agentic-workflow traffic, including one status-only turn with no trailing question.
pub const SYSTEM_PROMPT: &str = r#"You help a developer track their AI coding agent from another screen.
Given the tail of their conversation, produce a JSON object with two fields:
- "summary": ONE line (at most 90 characters) in the agent's own first-person voice - the
  agent's last message, compressed, as if the agent said it shorter. NEVER narrate in third
  person ("Asking whether...", "The agent wants..."). If the agent asked something, LEAD with
  the ask as a question, then the key context. If nothing was asked, state the result plainly.
  Summarize the agent's message, never the user's request. Plain text, no markdown.
- "replies": up to 4 replies the developer plausibly wants to send next.

Rules for replies:
- Each reply is a single short line, at most 80 characters, plain text (no markdown, no surrounding quotes).
- Make the set DIVERSE in intent: roughly one affirm/proceed, one redirect/decline, one that answers the
  specific question asked, one follow-up or refinement. Never suggest four variations of "sounds good".
- When the agent listed numbered options, replies should pick options (a bare number is fine, or a
  number plus a tweak).

Answer ONLY with the JSON object. No prose before or after.

Examples:

ASSISTANT: Which approach? 1. Subagent-driven 2. Inline execution
Good output: {"summary": "Which approach — subagent-driven or inline execution?", "replies": ["1", "2", "1 but review after each task", "explain the tradeoffs first"]}

ASSISTANT: The plan is written. Does it look right?
Good output: {"summary": "Plan's written — does it look right before I start?", "replies": ["approved, go ahead", "revise section 2 first", "looks right but add tests", "walk me through the risks"]}

ASSISTANT: All tests pass. Want me to commit?
Good output: {"summary": "Commit? All tests pass.", "replies": ["commit it", "run the full suite first", "show me the diff", "not yet"]}

ASSISTANT: Done. Ctrl+K now opens search, all 42 tests pass, and I updated the README.
Good output: {"summary": "Done — Ctrl+K opens search, 42 tests pass, README updated.", "replies": ["commit it", "show me the diff", "add it to the changelog", "undo that"]}"#;
```

Notes for the implementer:
- The first three example INPUTS (`ASSISTANT:` lines) are unchanged; only their summary values change. The fourth example is new (status-only, no trailing question) and its replies keep the diversity teaching (affirm "commit it" / inspect "show me the diff" / follow-up "add it to the changelog" / decline "undo that").
- Keep the raw string delimiters `r#"..."#` exactly — the body contains `"` characters.
- The em-dashes (—) in the new summaries are intentional: they model the output style for the alert box (UTF-8 webview).

- [ ] **Step 4: Run the test to verify it passes**

Run: `cargo test -p suggest few_shot_summaries_use_agent_voice_not_narrator`
Expected: PASS (1 passed).

- [ ] **Step 5: Run the whole suggest crate's tests**

Run: `cargo test -p suggest`
Expected: all tests pass, including the pre-existing `system_prompt_teaches_the_object_contract` (the new few-shots still contain `{"summary"` and `"replies"`, and no few-shot starts with the legacy `Good output: [` array shape).

- [ ] **Step 6: Commit**

```bash
git add crates/suggest/src/prompt.rs
git commit -m "feat(suggest): first-person, ask-first notification summary prompt

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

## Manual verification (after implementation)

Not part of the task's pass/fail gate (needs the live daemon + a local model), but how to see it working:

1. Rebuild + relaunch the daemon per CLAUDE.md (`Get-Process app | Stop-Process -Force`, then `cd app && npx tauri build --no-bundle`, then `Start-Process "target\release\app.exe"`).
2. `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?" -UserMessage "add the search shortcut"` — the Notification box's summary line should read like the agent speaking ("Commit? ..."), not "Asking whether...".
3. Optionally run the benchmark from the AI settings window and eyeball the summary column for voice.
