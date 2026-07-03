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
fn clean_line(s: &str, max: usize) -> Option<String> {
    let flattened: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s: String = flattened.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { return None; }
    Some(s.chars().take(max).collect())
}

/// Reply hygiene over a parsed JSON array: strings only, cleaned, deduped
/// case-insensitively, capped at MAX_REPLIES.
fn clean_replies(values: &[serde_json::Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let Some(s) = v.as_str() else { continue };
        let Some(s) = clean_line(s.trim(), MAX_REPLY_CHARS) else { continue };
        if out.iter().any(|e| e.eq_ignore_ascii_case(&s)) { continue; }
        out.push(s);
        if out.len() == MAX_REPLIES { break; }
    }
    out
}

/// Extract up to 4 clean reply strings from raw model output: strip `<think>` blocks, find the
/// first parseable JSON array anywhere in the text (fences/prose are skipped naturally), then
/// keep trimmed non-empty strings, truncated to 80 chars, deduped case-insensitively.
pub fn parse_suggestions(raw: &str) -> Vec<String> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    clean_replies(&values)
}

/// Parse a generation-call response under the OBJECT contract
/// `{"summary": "...", "replies": [...]}`, falling back to the legacy bare-array scan
/// (replies only, no summary) when the model ignored the object shape. Both branches are
/// `strip_think`-cleaned; the summary gets the same one-line hygiene as replies, capped
/// at 100 chars.
pub fn parse_generation(raw: &str) -> Generation {
    let cleaned = strip_think(raw);
    if let Some(obj) = first_json_object(&cleaned) {
        if let Some(arr) = obj["replies"].as_array() {
            return Generation {
                summary: obj["summary"].as_str().and_then(|s| clean_line(s.trim(), MAX_SUMMARY_CHARS)),
                replies: clean_replies(arr),
            };
        }
    }
    Generation { summary: None, replies: parse_suggestions(raw) }
}

/// Remove `<think>…</think>` blocks (reasoning models). An unclosed `<think>` drops the tail.
fn strip_think(s: &str) -> String {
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
fn first_json_array(s: &str) -> Option<Vec<serde_json::Value>> {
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
        assert_eq!(parse_suggestions(r#"["yes", "no"]"#), vec!["yes", "no"]);
    }

    #[test]
    fn parses_array_inside_markdown_fences_and_prose() {
        let raw = "Here you go:\n```json\n[\"commit it\", \"run tests first\"]\n```\nHope that helps!";
        assert_eq!(parse_suggestions(raw), vec!["commit it", "run tests first"]);
    }

    #[test]
    fn strips_think_blocks_before_scanning() {
        let raw = "<think>[\"not\", \"these\"] reasoning...</think>[\"real answer\"]";
        assert_eq!(parse_suggestions(raw), vec!["real answer"]);
    }

    #[test]
    fn unclosed_think_block_drops_the_tail() {
        assert!(parse_suggestions("<think>[\"a\"]").is_empty());
    }

    #[test]
    fn skips_non_string_elements_and_empties() {
        assert_eq!(parse_suggestions(r#"[1, "ok", null, "", ["nested"], "  go  "]"#), vec!["ok", "go"]);
    }

    #[test]
    fn dedupes_case_insensitively_and_caps_at_four() {
        let raw = r#"["Yes", "yes", "a", "b", "c", "d"]"#;
        assert_eq!(parse_suggestions(raw), vec!["Yes", "a", "b", "c"]);
    }

    #[test]
    fn truncates_each_reply_to_80_chars() {
        let long = "y".repeat(200);
        let raw = format!(r#"["{long}"]"#);
        assert_eq!(parse_suggestions(&raw)[0].chars().count(), 80);
    }

    #[test]
    fn brackets_inside_strings_do_not_confuse_the_scanner() {
        assert_eq!(parse_suggestions(r#"["use arr[0]", "ok"]"#), vec!["use arr[0]", "ok"]);
    }

    #[test]
    fn garbage_returns_empty() {
        assert!(parse_suggestions("Sorry, I can't help with that.").is_empty());
        assert!(parse_suggestions("").is_empty());
        assert!(parse_suggestions("[unclosed").is_empty());
    }

    #[test]
    fn control_chars_are_flattened_to_single_line() {
        assert_eq!(parse_suggestions("[\"yes\\nplease\"]"), vec!["yes please"]);
        assert_eq!(parse_suggestions("[\"a\\r\\n\\tb   c\"]"), vec!["a b c"]);
        // A reply that is ONLY control chars/whitespace is dropped entirely.
        assert!(parse_suggestions("[\"\\n\\t\"]").is_empty());
    }

    #[test]
    fn parse_generation_reads_object_with_summary_and_replies() {
        let raw = r#"{"summary": "Refactor done - asking whether to commit", "replies": ["commit it", "show me the diff"]}"#;
        let g = parse_generation(raw);
        assert_eq!(g.summary.as_deref(), Some("Refactor done - asking whether to commit"));
        assert_eq!(g.replies, vec!["commit it", "show me the diff"]);
    }

    #[test]
    fn parse_generation_tolerates_fences_prose_and_think_blocks() {
        let raw = "<think>{\"summary\": \"wrong\", \"replies\": []}</think>Here:\n```json\n{\"summary\": \"Tests pass\", \"replies\": [\"commit it\"]}\n```";
        let g = parse_generation(raw);
        assert_eq!(g.summary.as_deref(), Some("Tests pass"));
        assert_eq!(g.replies, vec!["commit it"]);
    }

    #[test]
    fn parse_generation_falls_back_to_bare_array_with_no_summary() {
        // A weak model that ignores the object contract and answers the OLD way still works.
        let g = parse_generation(r#"["yes", "no"]"#);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["yes", "no"]);
    }

    #[test]
    fn parse_generation_object_without_replies_key_falls_back_to_array_scan() {
        // An object lacking "replies" is not the contract shape; the array scan may still
        // salvage replies elsewhere in the text.
        let g = parse_generation(r#"{"summary": "x"} ["ok"]"#);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["ok"]);
    }

    #[test]
    fn parse_generation_flattens_and_caps_the_summary_at_100_chars() {
        let long = "s".repeat(300);
        let raw = format!(r#"{{"summary": "a\nb\t {long}", "replies": ["ok"]}}"#);
        let g = parse_generation(&raw);
        let s = g.summary.unwrap();
        assert!(s.starts_with("a b s"));
        assert!(!s.contains('\n'));
        assert_eq!(s.chars().count(), 100);
    }

    #[test]
    fn parse_generation_blank_or_missing_summary_is_none() {
        assert_eq!(parse_generation(r#"{"summary": "  \n ", "replies": ["ok"]}"#).summary, None);
        assert_eq!(parse_generation(r#"{"replies": ["ok"]}"#).summary, None);
        // Non-string summary is ignored, replies still parse.
        let g = parse_generation(r#"{"summary": 42, "replies": ["ok"]}"#);
        assert_eq!(g.summary, None);
        assert_eq!(g.replies, vec!["ok"]);
    }

    #[test]
    fn parse_generation_object_replies_get_reply_hygiene() {
        // Same rules as parse_suggestions: dedup, 80-char cap, max 4, skip empties/non-strings.
        let raw = r#"{"summary": "s", "replies": ["Yes", "yes", 1, "", "a", "b", "c", "d"]}"#;
        let g = parse_generation(raw);
        assert_eq!(g.replies, vec!["Yes", "a", "b", "c"]);
    }

    #[test]
    fn parse_generation_garbage_yields_empty() {
        let g = parse_generation("Sorry, I can't help with that.");
        assert_eq!(g.summary, None);
        assert!(g.replies.is_empty());
    }
}
