//! Prompt construction for suggestion generation, plus benchmark scenarios and judge prompts.

use protocol::RecentMessage;

const MAX_MSG_CHARS: usize = 2000;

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
- When the agent listed numbered options, those options are already on screen as canned replies -
  never answer with a bare number or restate an option; suggest a number plus a tweak, or a
  different follow-up entirely.

Answer ONLY with the JSON object. No prose before or after.

Examples:

ASSISTANT: Which approach? 1. Subagent-driven 2. Inline execution
Good output: {"summary": "Which approach — subagent-driven or inline execution?", "replies": ["1 but review after each task", "2 if it's simpler", "explain the tradeoffs first", "can we combine both?"]}

ASSISTANT: The plan is written. Does it look right?
Good output: {"summary": "Plan's written — does it look right before I start?", "replies": ["approved, go ahead", "revise section 2 first", "looks right but add tests", "walk me through the risks"]}

ASSISTANT: All tests pass. Want me to commit?
Good output: {"summary": "Commit? All tests pass.", "replies": ["commit it", "run the full suite first", "show me the diff", "not yet"]}

ASSISTANT: Done. Ctrl+K now opens search, all 42 tests pass, and I updated the README.
Good output: {"summary": "Done — Ctrl+K opens search, 42 tests pass, README updated.", "replies": ["commit it", "show me the diff", "add it to the changelog", "undo that"]}"#;

/// Keep the LAST `max` chars (newest-biased).
fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { s.chars().skip(n - max).collect() }
}

/// The user-role prompt: the transcript tail, the canned replies to avoid duplicating,
/// and the output contract restated.
pub fn build_user_prompt(exchanges: &[RecentMessage], rule_replies: &[String]) -> String {
    let mut p = String::from("Conversation tail:\n\n");
    for m in exchanges {
        let role = if m.role == "user" { "USER" } else { "ASSISTANT" };
        p.push_str(&format!("{role}: {}\n\n", tail_chars(&m.text, MAX_MSG_CHARS)));
    }
    if !rule_replies.is_empty() {
        p.push_str(&format!(
            "The user already has these canned replies on screen: {}\nDo NOT suggest any of them or trivial variants of them (rewording, added filler, punctuation or case changes) - each of your replies must offer something these do not.\n\n",
            serde_json::to_string(rule_replies).unwrap_or_default()
        ));
    }
    p.push_str("Reply with ONLY the JSON object {\"summary\": \"...\", \"replies\": [up to 4 strings]}.");
    p
}

/// Compiled-in benchmark scenarios (name, conversation tail). Judged/eyeballed by the user;
/// edit here if one ages badly. Each ends with an assistant message (the thing being replied to).
pub fn benchmark_scenarios() -> Vec<(&'static str, Vec<RecentMessage>)> {
    let m = |role: &str, text: &str| RecentMessage { role: role.into(), text: text.into() };
    vec![
        ("numbered-options", vec![
            m("user", "lets figure out how to store the cache"),
            m("assistant", "Which storage approach should we use?\n1. SQLite - robust, adds a dependency\n2. JSON file - simple, no deps\n3. In-memory only - fastest, lost on restart"),
        ]),
        ("plan-approval", vec![
            m("user", "write the implementation plan for the export feature"),
            m("assistant", "Plan written and saved to docs/plans/export.md with 6 tasks covering the CSV writer, the endpoint, and tests. Does it look right before I start?"),
        ]),
        ("spec-review", vec![
            m("user", "ok write that up"),
            m("assistant", "Spec written and committed to docs/specs/dark-mode.md. Please review it and let me know if you want changes before we plan the implementation."),
        ]),
        ("bug-found", vec![
            m("user", "why does the login page hang?"),
            m("assistant", "Found it - the session refresh awaits a fetch that never times out when the API is down. Want me to add a 10s timeout and a retry?"),
        ]),
        ("completion-report", vec![
            m("user", "add the keyboard shortcut for search"),
            m("assistant", "Done. Ctrl+K now opens search, all 42 tests pass, and I updated the README. Want me to commit?"),
        ]),
    ]
}

/// Judge output shape: average score + one-line verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct JudgeVerdict {
    pub avg: f64,
    pub verdict: String,
}

pub const JUDGE_SYSTEM_PROMPT: &str = r#"You evaluate reply suggestions produced by a small model for a developer's click-to-reply palette.
For each scenario you are given the suggestions it produced. Score each scenario 0-10 on: would a
developer actually click one of these? (relevance to the message, brevity, coverage of the options).
Answer ONLY with a JSON object: {"scores": [<one number per scenario, in order>], "verdict": "<one short sentence overall>"}"#;

/// The judge's user prompt: every scenario name + the suggestions the model produced for it.
pub fn build_judge_prompt(results: &[(String, Vec<String>)]) -> String {
    let mut p = String::from("Scenario results to score (return one score per scenario, in order, plus a verdict):\n\n");
    for (name, suggestions) in results {
        p.push_str(&format!(
            "Scenario \"{name}\": {}\n",
            serde_json::to_string(suggestions).unwrap_or_default()
        ));
    }
    p.push_str("\nRemember: answer ONLY with the JSON object {\"scores\": [...], \"verdict\": \"...\"}.");
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, text: &str) -> RecentMessage {
        RecentMessage { role: role.into(), text: text.into() }
    }

    #[test]
    fn user_prompt_contains_transcript_roles_and_texts() {
        let p = build_user_prompt(
            &[msg("user", "fix the login bug"), msg("assistant", "Fixed. Commit?")],
            &["sounds good".into()],
        );
        assert!(p.contains("USER: fix the login bug"));
        assert!(p.contains("ASSISTANT: Fixed. Commit?"));
        assert!(p.contains("sounds good")); // dedup list present
        assert!(p.contains("JSON object"));  // output contract restated
    }

    #[test]
    fn system_prompt_teaches_the_object_contract() {
        assert!(SYSTEM_PROMPT.contains(r#"{"summary""#));
        assert!(SYSTEM_PROMPT.contains(r#""replies""#));
        // Few-shots must model the object shape, not the legacy bare array.
        assert!(!SYSTEM_PROMPT.contains("Good output: ["));
    }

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

    #[test]
    fn user_prompt_truncates_each_message_to_2000_chars_keeping_tail() {
        let long = format!("{}IMPORTANT-END", "x".repeat(3000));
        let p = build_user_prompt(&[msg("assistant", &long)], &[]);
        // Newest end survives...
        assert!(p.contains("IMPORTANT-END"));
        // ...and EXACTLY 2000 chars of the message survive: the marker is 13 chars, so
        // precisely 1987 x's remain. Counting x's pins MAX_MSG_CHARS itself — an
        // off-by-one or wrong constant changes this count.
        let xs = p.chars().filter(|c| *c == 'x').count();
        assert_eq!(xs, 2000 - "IMPORTANT-END".len());
    }

    #[test]
    fn user_prompt_omits_dedup_section_when_no_rule_replies() {
        let p = build_user_prompt(&[msg("assistant", "hi")], &[]);
        assert!(!p.contains("canned replies on screen"));
    }

    #[test]
    fn user_prompt_dedup_hint_forbids_trivial_variants() {
        let p = build_user_prompt(&[msg("assistant", "Done.")], &["sounds good".into()]);
        assert!(p.contains("canned replies on screen"));
        assert!(p.contains("trivial variants"));
        assert!(p.contains("sounds good"));
    }

    #[test]
    fn there_are_five_benchmark_scenarios_each_ending_with_assistant() {
        let s = benchmark_scenarios();
        assert_eq!(s.len(), 5);
        for (name, msgs) in &s {
            assert!(!name.is_empty());
            assert_eq!(msgs.last().unwrap().role, "assistant");
        }
    }

    #[test]
    fn judge_prompt_lists_every_scenario_and_its_suggestions() {
        let p = build_judge_prompt(&[
            ("plan-approval".into(), vec!["approved".into(), "revise section 2".into()]),
        ]);
        assert!(p.contains("plan-approval"));
        assert!(p.contains("revise section 2"));
        assert!(p.contains("scores"));
    }

    #[test]
    fn parse_judge_reads_scores_and_verdict() {
        let raw = "Sure! {\"scores\": [8, 6, 7], \"verdict\": \"solid, a bit generic\"} done";
        let v = crate::parse_judge(raw).unwrap();
        assert!((v.avg - 7.0).abs() < 0.001);
        assert_eq!(v.verdict, "solid, a bit generic");
    }

    #[test]
    fn parse_judge_rejects_garbage_and_empty_scores() {
        assert!(crate::parse_judge("no json here").is_none());
        assert!(crate::parse_judge("{\"scores\": [], \"verdict\": \"x\"}").is_none());
    }

    #[test]
    fn system_prompt_forbids_bare_number_parrots() {
        assert!(!SYSTEM_PROMPT.contains("a bare number is fine"));
        assert!(SYSTEM_PROMPT.contains("never answer with a bare number"));
        // The numbered-options few-shot must not model bare-number replies.
        assert!(!SYSTEM_PROMPT.contains(r#""replies": ["1", "2""#));
    }
}
