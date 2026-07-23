//! Tolerant extraction of reply suggestions from raw model output.

use crate::prompt::JudgeVerdict;

const MAX_REPLIES: usize = 4;
const MAX_REPLY_CHARS: usize = 80;
const MAX_SUMMARY_CHARS: usize = 100;

/// One generation-call result: an optional one-line summary of Claude's last message
/// (shown in the Notification alert box) plus the reply suggestions (the palette).
#[derive(Debug, Clone, PartialEq)]
pub struct Generation {
    pub summary: Option<String>,
    pub replies: Vec<String>,
}

/// Flatten to one terminal-safe line: control chars (incl. \r \n \t) become spaces before
/// collapsing/truncation, so a model-emitted newline can't be typed as an Enter keypress by
/// `foreground::type_text` and submit an extra message. None if nothing printable remains.
pub(crate) fn clean_line(s: &str, max: usize) -> Option<String> {
    let flattened: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s: String = flattened.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { return None; }
    Some(s.chars().take(max).collect())
}

/// Normalize for near-duplicate comparison: lowercase, strip everything but
/// letters/digits/whitespace, collapse whitespace. Unicode letters survive.
fn normalize(s: &str) -> String {
    let kept: String = s.to_lowercase().chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Practically the same": normalized-equal, or one side's token sequence appears
/// contiguously inside the other's — with the guard that the shorter side must have
/// >= 2 tokens, so a 1-token reply can only match exactly. Token-based, never raw
/// substring, so "run it" can't match inside "outrun it".
fn is_near_duplicate(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    if na == nb { return true; }
    let ta: Vec<&str> = na.split_whitespace().collect();
    let tb: Vec<&str> = nb.split_whitespace().collect();
    let (short, long) = if ta.len() <= tb.len() { (&ta, &tb) } else { (&tb, &ta) };
    short.len() >= 2 && long.windows(short.len()).any(|w| w == short.as_slice())
}

/// If `rule`'s normalized form starts with an all-digit token (e.g. "1. Merge back to main
/// locally" -> "1"), return that token. Directional (rule-vs-reply, not symmetric like
/// `is_near_duplicate`): a numbered on-screen option's leading digit is the parrot risk, not
/// any digit token elsewhere in an AI reply.
fn bare_number_of(rule: &str) -> Option<String> {
    let normalized = normalize(rule);
    let first = normalized.split_whitespace().next()?;
    if !first.is_empty() && first.chars().all(|c| c.is_ascii_digit()) {
        Some(first.to_string())
    } else {
        None
    }
}

/// Reply hygiene over a parsed JSON array: strings only, cleaned, deduped against each
/// other (normalized equality) and against `exclude` (the rule-based replies already on
/// screen; near-duplicate check, plus the bare-number-of-a-numbered-option check), capped
/// at MAX_REPLIES. Exclusion runs BEFORE the cap, so a dropped dupe frees its slot for the
/// next candidate.
fn clean_replies(values: &[serde_json::Value], exclude: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let Some(s) = v.as_str() else { continue };
        let Some(s) = clean_line(s.trim(), MAX_REPLY_CHARS) else { continue };
        let normalized_s = normalize(&s);
        if out.iter().any(|e| normalize(e) == normalized_s) { continue; }
        if exclude.iter().any(|r| {
            is_near_duplicate(&s, r) || bare_number_of(r).is_some_and(|n| n == normalized_s)
        }) {
            continue;
        }
        out.push(s);
        if out.len() == MAX_REPLIES { break; }
    }
    out
}

/// Extract up to 4 clean reply strings from raw model output: strip `<think>` blocks, find the
/// first parseable JSON array anywhere in the text (fences/prose are skipped naturally), then
/// keep trimmed non-empty strings, truncated to 80 chars, deduped (normalized) against each
/// other and against `exclude` (the canned replies already on screen).
pub fn parse_suggestions(raw: &str, exclude: &[String]) -> Vec<String> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    clean_replies(&values, exclude)
}

/// Parse a generation-call response under the OBJECT contract
/// `{"summary": "...", "replies": [...]}`, falling back to the legacy bare-array scan
/// (replies only, no summary) when the model ignored the object shape. Both branches are
/// `strip_think`-cleaned; the summary gets the same one-line hygiene as replies, capped
/// at 100 chars. Replies near-duplicating an `exclude` entry are dropped.
pub fn parse_generation(raw: &str, exclude: &[String]) -> Generation {
    let cleaned = strip_think(raw);
    if let Some(obj) = first_json_object(&cleaned) {
        if let Some(arr) = obj["replies"].as_array() {
            return Generation {
                summary: obj["summary"].as_str().and_then(|s| clean_line(s.trim(), MAX_SUMMARY_CHARS)),
                replies: clean_replies(arr, exclude),
            };
        }
    }
    Generation { summary: None, replies: parse_suggestions(raw, exclude) }
}

/// Remove `<think>…</think>` blocks (reasoning models). An unclosed `<think>` drops the tail.
pub(crate) fn strip_think(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        match rest.find("<think>") {
            None => { out.push_str(rest); return out; }
            Some(i) => {
                out.push_str(&rest[..i]);
                match rest[i..].find("</think>") {
                    Some(j) => rest = &rest[i + j + "</think>".len()..],
                    None => return out,
                }
            }
        }
    }
}

/// The first substring that parses as a JSON array. Bracket matching is string- and
/// escape-aware so `"arr[0]"` inside a string cannot unbalance the scan.
pub(crate) fn first_json_array(s: &str) -> Option<Vec<serde_json::Value>> {
    for (i, c) in s.char_indices() {
        if c != '[' { continue; }
        if let Some(end) = matching_bracket(&s[i..]) {
            if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s[i..=i + end]) {
                return Some(v);
            }
        }
    }
    None
}

/// Byte index (within `s`) of the `]` matching the `[` at byte 0; None if unbalanced.
fn matching_bracket(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in s.char_indices() {
        if escape { escape = false; continue; }
        match c {
            '\\' if in_str => escape = true,
            '"' => in_str = !in_str,
            '[' if !in_str => depth += 1,
            ']' if !in_str => { depth -= 1; if depth == 0 { return Some(i); } }
            _ => {}
        }
    }
    None
}

/// Parse the judge's JSON object (tolerantly: first `{...}` in the text with a non-empty
/// numeric "scores" array and a "verdict" string).
pub fn parse_judge(raw: &str) -> Option<JudgeVerdict> {
    let cleaned = strip_think(raw);
    let v = first_json_object(&cleaned)?;
    let scores: Vec<f64> = v["scores"].as_array()?
        .iter().filter_map(|s| s.as_f64()).collect();
    if scores.is_empty() { return None; }
    Some(JudgeVerdict {
        avg: scores.iter().sum::<f64>() / scores.len() as f64,
        verdict: v["verdict"].as_str().unwrap_or("").to_string(),
    })
}

/// The first substring that parses as a JSON object (brace matching, string/escape aware).
fn first_json_object(s: &str) -> Option<serde_json::Value> {
    for (i, c) in s.char_indices() {
        if c != '{' { continue; }
        if let Some(end) = matching_brace(&s[i..]) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s[i..=i + end]) {
                if v.is_object() { return Some(v); }
            }
        }
    }
    None
}

/// Byte index of the `}` matching the `{` at byte 0; None if unbalanced.
fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in s.char_indices() {
        if escape { escape = false; continue; }
        match c {
            '\\' if in_str => escape = true,
            '"' => in_str = !in_str,
            '{' if !in_str => depth += 1,
            '}' if !in_str => { depth -= 1; if depth == 0 { return Some(i); } }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_bare_json_array() {
        assert_eq!(parse_suggestions(r#"["yes", "no"]"#, &[]), vec!["yes", "no"]);
    }

    #[test]
    fn parses_array_inside_markdown_fences_and_prose() {
        let raw = "Here you go:\n```json\n[\"commit it\", \"run tests first\"]\n```\nHope that helps!";
        assert_eq!(parse_suggestions(raw, &[]), vec!["commit it", "run tests first"]);
    }

    #[test]
    fn strips_think_blocks_before_scanning() {
        let raw = "<think>[\"not\", \"these\"] reasoning...</think>[\"real answer\"]";
        assert_eq!(parse_suggestions(raw, &[]), vec!["real answer"]);
    }

    #[test]
    fn unclosed_think_block_drops_the_tail() {
        assert!(parse_suggestions("<think>[\"a\"]", &[]).is_empty());
    }

    #[test]
    fn skips_non_string_elements_and_empties() {
        assert_eq!(parse_suggestions(r#"[1, "ok", null, "", ["nested"], "  go  "]"#, &[]), vec!["ok", "go"]);
    }

    #[test]
    fn dedupes_case_insensitively_and_caps_at_four() {
        let raw = r#"["Yes", "yes", "a", "b", "c", "d"]"#;
        assert_eq!(parse_suggestions(raw, &[]), vec!["Yes", "a", "b", "c"]);
    }

    #[test]
    fn truncates_each_reply_to_80_chars() {
        let long = "y".repeat(200);
        let raw = format!(r#"["{long}"]"#);
        assert_eq!(parse_suggestions(&raw, &[])[0].chars().count(), 80);
    }

    #[test]
    fn brackets_inside_strings_do_not_confuse_the_scanner() {
        assert_eq!(parse_suggestions(r#"["use arr[0]", "ok"]"#, &[]), vec!["use arr[0]", "ok"]);
    }

    #[test]
    fn garbage_returns_empty() {
        assert!(parse_suggestions("Sorry, I can't help with that.", &[]).is_empty());
        assert!(parse_suggestions("", &[]).is_empty());
        assert!(parse_suggestions("[unclosed", &[]).is_empty());
    }

    #[test]
    fn control_chars_are_flattened_to_single_line() {
        assert_eq!(parse_suggestions("[\"yes\\nplease\"]", &[]), vec!["yes please"]);
        assert_eq!(parse_suggestions("[\"a\\r\\n\\tb   c\"]", &[]), vec!["a b c"]);
        // A reply that is ONLY control chars/whitespace is dropped entirely.
        assert!(parse_suggestions("[\"\\n\\t\"]", &[]).is_empty());
    }

    #[test]
    fn parse_generation_reads_object_with_summary_and_replies() {
        let raw = r#"{"summary": "Refactor done - asking whether to commit", "replies": ["commit it", "show me the diff"]}"#;
        let g = parse_generation(raw, &[]);
        assert_eq!(g.summary.as_deref(), Some("Refactor done - asking whether to commit"));
        assert_eq!(g.replies, vec!["commit it", "show me the diff"]);
    }

    #[test]
    fn parse_generation_tolerates_fences_prose_and_think_blocks() {
        let raw = "<think>{\"summary\": \"wrong\", \"replies\": []}</think>Here:\n```json\n{\"summary\": \"Tests pass\", \"replies\": [\"commit it\"]}\n```";
        let g = parse_generation(raw, &[]);
        assert_eq!(g.summary.as_deref(), Some("Tests pass"));
        assert_eq!(g.replies, vec!["commit it"]);
    }

    #[test]
    fn parse_generation_falls_back_to_bare_array_with_no_summary() {
        // A weak model that ignores the object contract and answers the OLD way still works.
        let g = parse_generation(r#"["yes", "no"]"#, &[]);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["yes", "no"]);
    }

    #[test]
    fn parse_generation_object_without_replies_key_falls_back_to_array_scan() {
        // An object lacking "replies" is not the contract shape; the array scan may still
        // salvage replies elsewhere in the text.
        let g = parse_generation(r#"{"summary": "x"} ["ok"]"#, &[]);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["ok"]);
    }

    #[test]
    fn parse_generation_flattens_and_caps_the_summary_at_100_chars() {
        let long = "s".repeat(300);
        let raw = format!(r#"{{"summary": "a\nb\t {long}", "replies": ["ok"]}}"#);
        let g = parse_generation(&raw, &[]);
        let s = g.summary.unwrap();
        assert!(s.starts_with("a b s"));
        assert!(!s.contains('\n'));
        assert_eq!(s.chars().count(), 100);
    }

    #[test]
    fn parse_generation_blank_or_missing_summary_is_none() {
        assert_eq!(parse_generation(r#"{"summary": "  \n ", "replies": ["ok"]}"#, &[]).summary, None);
        assert_eq!(parse_generation(r#"{"replies": ["ok"]}"#, &[]).summary, None);
        // Non-string summary is ignored, replies still parse.
        let g = parse_generation(r#"{"summary": 42, "replies": ["ok"]}"#, &[]);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["ok"]);
    }

    #[test]
    fn parse_generation_object_replies_get_reply_hygiene() {
        // Same rules as parse_suggestions: dedup, 80-char cap, max 4, skip empties/non-strings.
        let raw = r#"{"summary": "s", "replies": ["Yes", "yes", 1, "", "a", "b", "c", "d"]}"#;
        let g = parse_generation(raw, &[]);
        assert_eq!(g.replies, vec!["Yes", "a", "b", "c"]);
    }

    #[test]
    fn parse_generation_garbage_yields_empty() {
        let g = parse_generation("Sorry, I can't help with that.", &[]);
        assert_eq!(g.summary, None);
        assert!(g.replies.is_empty());
    }

    #[test]
    fn excludes_normalized_variants_of_rule_replies() {
        let rules = vec!["commit it".to_string(), "ok".to_string()];
        // Case/punctuation variant of a rule reply is dropped.
        assert_eq!(parse_suggestions(r#"["Commit it!", "show me the diff"]"#, &rules), vec!["show me the diff"]);
        // A 1-token rule still kills its exact (normalized) match.
        assert!(parse_suggestions(r#"["OK"]"#, &rules).is_empty());
    }

    #[test]
    fn excludes_token_containment_in_both_directions() {
        // Rule contained in the AI reply (filler around a rule reply).
        let rules = vec!["commit it".to_string()];
        assert!(parse_suggestions(r#"["Yes, commit it", "commit it and push"]"#, &rules).is_empty());
        // AI reply contained in the rule (shorter side is the 2-token AI reply).
        let long_rule = vec!["sounds good to me".to_string()];
        assert!(parse_suggestions(r#"["sounds good"]"#, &long_rule).is_empty());
    }

    #[test]
    fn one_token_side_never_matches_by_containment() {
        let rules = vec!["ok".to_string(), "commit it".to_string()];
        // A 1-token rule does not kill a longer reply that contains it.
        assert_eq!(parse_suggestions(r#"["look ok to you?"]"#, &rules), vec!["look ok to you?"]);
        // A 1-token AI reply survives a longer rule that contains it.
        assert_eq!(parse_suggestions(r#"["commit"]"#, &rules), vec!["commit"]);
    }

    #[test]
    fn containment_is_token_based_not_substring() {
        let rules = vec!["run it".to_string()];
        // "outrun it" contains the substring "run it" but not the token sequence [run, it].
        assert_eq!(parse_suggestions(r#"["outrun it"]"#, &rules), vec!["outrun it"]);
    }

    #[test]
    fn excluded_dupes_free_slots_before_the_cap() {
        // 5 candidates, one a rule dupe: all 4 non-dupes survive (filter runs pre-cap).
        let rules = vec!["sounds good".to_string()];
        assert_eq!(
            parse_suggestions(r#"["sounds good", "a", "b", "c", "d"]"#, &rules),
            vec!["a", "b", "c", "d"]
        );
    }

    #[test]
    fn self_dedup_is_normalized_not_just_case_insensitive() {
        // Punctuation variants from the model itself collapse too (first one wins).
        assert_eq!(parse_suggestions(r#"["Commit it!", "commit it"]"#, &[]), vec!["Commit it!"]);
    }

    #[test]
    fn parse_generation_excludes_rule_dupes_too() {
        let rules = vec!["commit it".to_string()];
        let raw = r#"{"summary": "Commit? All tests pass.", "replies": ["yes, commit it", "show me the diff"]}"#;
        let g = parse_generation(raw, &rules);
        assert_eq!(g.summary.as_deref(), Some("Commit? All tests pass."));
        assert_eq!(g.replies, vec!["show me the diff"]);
    }

    #[test]
    fn bare_number_replies_duplicate_their_numbered_option() {
        let rules = vec!["1. Merge back to main locally".to_string(), "2) Push and create a PR".to_string()];
        // Bare numbers (and punctuation variants) of an on-screen option are parrots.
        assert!(parse_suggestions(r#"["1", "2."]"#, &rules).is_empty());
        // A number PLUS a tweak is a genuinely different reply.
        assert_eq!(
            parse_suggestions(r#"["1 but review after each task"]"#, &rules),
            vec!["1 but review after each task"]
        );
        // "10" is not "1"; non-numbered rules produce no bare-number matches.
        let other = vec!["sounds good".to_string()];
        assert_eq!(parse_suggestions(r#"["10"]"#, &rules), vec!["10"]);
        assert_eq!(parse_suggestions(r#"["1"]"#, &other), vec!["1"]);
    }
}
