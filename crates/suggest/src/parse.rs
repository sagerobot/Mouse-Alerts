//! Tolerant extraction of reply suggestions from raw model output.

use crate::prompt::JudgeVerdict;

const MAX_REPLIES: usize = 4;
const MAX_REPLY_CHARS: usize = 80;

/// Extract up to 4 clean reply strings from raw model output: strip `<think>` blocks, find the
/// first parseable JSON array anywhere in the text (fences/prose are skipped naturally), then
/// keep trimmed non-empty strings, truncated to 80 chars, deduped case-insensitively.
pub fn parse_suggestions(raw: &str) -> Vec<String> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let Some(s) = v.as_str() else { continue };
        let s = s.trim();
        if s.is_empty() { continue; }
        // Flatten to a single terminal-safe line: control chars (incl. \r \n \t) become spaces
        // before collapsing/truncation, so a model-emitted newline can't be typed as an Enter
        // keypress by `foreground::type_text` and submit an extra message.
        let flattened: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let s: String = flattened.split_whitespace().collect::<Vec<_>>().join(" ");
        if s.is_empty() { continue; }
        let s: String = s.chars().take(MAX_REPLY_CHARS).collect();
        if out.iter().any(|e| e.eq_ignore_ascii_case(&s)) { continue; }
        out.push(s);
        if out.len() == MAX_REPLIES { break; }
    }
    out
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
}
