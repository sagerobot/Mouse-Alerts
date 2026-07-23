//! Prompt-clarifier ("enhance prompt"): find the small concrete decisions a draft prompt
//! leaves unspecified, each with candidate answers. The model only ever PROPOSES options;
//! the user decides. Parsing is strict-but-tolerant: garbage output = no points, never an error.

use crate::parse::{clean_line, first_json_array, strip_think};
use protocol::RecentMessage;

const MAX_OPTIONS: usize = 6;
const MIN_OPTIONS: usize = 2;
const MAX_POINT_CHARS: usize = 120;
const MAX_KEY_CHARS: usize = 40;
const MAX_OPTION_CHARS: usize = 60;
const MAX_CTX_CHARS: usize = 1200;

/// One underspecified decision in the draft, with candidate answers (most likely first).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct VaguePoint {
    /// One-line question to the developer.
    pub point: String,
    /// 2-4 word noun label used in the appended "Clarifications:" block.
    pub key: String,
    pub options: Vec<String>,
}

pub const ENHANCE_SYSTEM_PROMPT: &str = r#"You review a developer's DRAFT instruction to a coding agent before it is sent. List the small, concrete decisions the draft leaves unspecified that the developer would want to decide themselves - durations, sizes, key/button choices, counts, which of two named things is meant.
Rules:
- Only include a point when the draft genuinely leaves it open AND it is simple and concretely answerable. Do not invent requirements. Do not ask about code style, process, or things the agent can decide fine on its own.
- Returning an empty array [] is a GOOD answer for a complete draft. Most drafts need 0-2 points.
- Each point: "point" = one short question to the developer; "key" = a 2-4 word noun label like "timer duration"; "options" = 2 to 6 short plausible answers, most likely first.
- Answer ONLY with the JSON array. No prose.
Examples:
Draft: "add a timer that closes the popup"
Output: [{"point":"How long should the timer run before closing?","key":"timer duration","options":["3 s","5 s","10 s","30 s"]}]
Draft: "rename engage_hwnd to alert_target_hwnd everywhere and update the comments"
Output: []"#;

/// User-role prompt: optional conversation tail (newest-biased), the draft, contract restated.
pub fn build_enhance_prompt(draft: &str, exchanges: &[RecentMessage]) -> String {
    let mut p = String::new();
    if !exchanges.is_empty() {
        p.push_str("Recent conversation (context only - the draft below is what you analyze):\n\n");
        for m in exchanges {
            let role = if m.role == "user" { "USER" } else { "ASSISTANT" };
            let text: String = {
                let n = m.text.chars().count();
                if n <= MAX_CTX_CHARS { m.text.clone() } else { m.text.chars().skip(n - MAX_CTX_CHARS).collect() }
            };
            p.push_str(&format!("{role}: {text}\n\n"));
        }
    }
    p.push_str(&format!("Draft instruction:\n{draft}\n\nReply with ONLY the JSON array of points ([] if none)."));
    p
}

/// Extract up to `max` well-formed points. Any structural failure drops the entry (or
/// everything) silently - the live path shows "nothing vague found" rather than an error.
pub fn parse_vague_points(raw: &str, max: usize) -> Vec<VaguePoint> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    let mut out = Vec::new();
    for v in values {
        if out.len() >= max { break; }
        let Some(point) = v["point"].as_str().and_then(|s| clean_line(s.trim(), MAX_POINT_CHARS)) else { continue };
        let options: Vec<String> = v["options"].as_array().map(|a| {
            a.iter()
                .filter_map(|o| o.as_str())
                .filter_map(|o| clean_line(o.trim(), MAX_OPTION_CHARS))
                .take(MAX_OPTIONS)
                .collect()
        }).unwrap_or_default();
        if options.len() < MIN_OPTIONS { continue; }
        let key = v["key"].as_str().and_then(|s| clean_line(s.trim(), MAX_KEY_CHARS))
            .unwrap_or_else(|| point.chars().take(MAX_KEY_CHARS).collect());
        out.push(VaguePoint { point, key, options });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::RecentMessage;

    #[test]
    fn prompt_contains_draft_context_and_contract() {
        let p = build_enhance_prompt(
            "add a timer to the popup",
            &[RecentMessage { role: "assistant".into(), text: "Done with the popup.".into() }],
        );
        assert!(p.contains("add a timer to the popup"));
        assert!(p.contains("Done with the popup."));
        assert!(p.contains("JSON array"));
    }

    #[test]
    fn prompt_omits_context_section_when_no_exchanges() {
        let p = build_enhance_prompt("do the thing", &[]);
        assert!(!p.contains("Recent conversation"));
        assert!(p.contains("do the thing"));
    }

    #[test]
    fn parses_points_clamping_options_and_count() {
        let raw = r#"Sure! [
          {"point":"How long should the timer run?","key":"timer duration","options":["3 s","5 s","10 s"]},
          {"point":"Which corner?","key":"popup corner","options":["top-right","bottom-right"]},
          {"point":"Third","key":"k3","options":["a","b"]},
          {"point":"Fourth","key":"k4","options":["a","b"]},
          {"point":"Fifth","key":"k5","options":["a","b"]}
        ] done"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts.len(), 4); // capped at max
        assert_eq!(pts[0].key, "timer duration");
        assert_eq!(pts[0].options, vec!["3 s", "5 s", "10 s"]);
    }

    #[test]
    fn drops_malformed_entries_and_single_option_points() {
        let raw = r#"[
          {"point":"ok","key":"k","options":["a","b"]},
          {"point":"only one option","key":"k2","options":["a"]},
          {"point":"no options","key":"k3"},
          {"key":"no point text","options":["a","b"]},
          "not an object"
        ]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts.len(), 1);
        assert_eq!(pts[0].key, "k");
    }

    #[test]
    fn caps_option_list_at_six_and_cleans_lines() {
        let raw = r#"[{"point":"p","key":"k","options":["a","b","c","d","e","f","g","h"]}]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts[0].options.len(), 6);
        // Control chars in strings are flattened to one line.
        let raw2 = "[{\"point\":\"line\\nbreak\",\"key\":\"k\",\"options\":[\"a\",\"b\"]}]";
        assert_eq!(parse_vague_points(raw2, 4)[0].point, "line break");
    }

    #[test]
    fn garbage_and_empty_input_yield_no_points() {
        assert!(parse_vague_points("no json here", 4).is_empty());
        assert!(parse_vague_points("[]", 4).is_empty());
        assert!(parse_vague_points("", 4).is_empty());
    }

    #[test]
    fn missing_key_falls_back_to_truncated_point() {
        let raw = r#"[{"point":"Which mouse button should trigger it?","options":["MB4","MB5"]}]"#;
        let pts = parse_vague_points(raw, 4);
        assert_eq!(pts[0].key, "Which mouse button should trigger it?");
    }

    #[test]
    fn system_prompt_forbids_inventing_and_allows_empty() {
        assert!(ENHANCE_SYSTEM_PROMPT.contains("not invent"));
        assert!(ENHANCE_SYSTEM_PROMPT.contains("[]"));
    }

    #[test]
    fn max_zero_returns_no_points() {
        let raw = r#"[{"point":"p","key":"k","options":["a","b"]}]"#;
        assert!(parse_vague_points(raw, 0).is_empty());
    }
}
