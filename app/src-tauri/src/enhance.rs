//! Prompt clarifier: capture the Claude Code draft, Q&A the vague points, append the answers.
//! Pure parsing/formatting here is unit-tested; Win32 keystrokes live in `foreground`.

/// Longest clarifications block we will type (keystroke-burst / undo sanity cap).
pub const MAX_BLOCK_CHARS: usize = 400;

/// The `display` text of the newest history.jsonl entry at/after `since_epoch_ms`.
/// `jsonl_tail` is the tail of the file (one JSON object per line); unparseable lines skip.
pub fn latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64) -> Option<String> {
    jsonl_tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        (v["timestamp"].as_u64()? >= since_epoch_ms)
            .then(|| v["display"].as_str().map(String::from))
            .flatten()
    })
}

/// Build the appended block: `\n\nClarifications: key = answer; ...` — or "" when empty.
pub fn clarifications_block(answers: &[(String, String)]) -> String {
    let one_line = |s: &str| -> String {
        s.chars()
            // Skip non-BMP chars first (emoji & surrogates would type as 2 UTF-16 units
            // but undo as 1 backspace — prevent undo replay mismatch).
            .filter(|c| c.len_utf16() == 1)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let parts: Vec<String> = answers
        .iter()
        .filter_map(|(k, a)| {
            let (k, a) = (one_line(k), one_line(a));
            (!k.is_empty() && !a.is_empty()).then(|| format!("{k} = {a}"))
        })
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    format!("\n\nClarifications: {}.", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = concat!(
        r#"{"display":"older draft","pastedContents":{},"timestamp":100,"project":"C:\\p","sessionId":"s"}"#, "\n",
        r#"not json at all"#, "\n",
        r#"{"display":"the draft [Image #1]","pastedContents":{},"timestamp":2000,"project":"C:\\p","sessionId":"s"}"#, "\n",
    );

    #[test]
    fn picks_newest_entry_at_or_after_cutoff() {
        assert_eq!(latest_draft_since(LINES, 1500).as_deref(), Some("the draft [Image #1]"));
        assert_eq!(latest_draft_since(LINES, 2000).as_deref(), Some("the draft [Image #1]"));
    }

    #[test]
    fn none_when_nothing_new_or_input_empty() {
        assert!(latest_draft_since(LINES, 3000).is_none());
        assert!(latest_draft_since("", 0).is_none());
        assert!(latest_draft_since("garbage\nmore garbage", 0).is_none());
    }

    #[test]
    fn last_matching_line_wins() {
        let two = format!(
            "{}{}",
            r#"{"display":"first","pastedContents":{},"timestamp":500,"project":"p","sessionId":"s"}"#
                .to_owned()
                + "\n",
            r#"{"display":"second","pastedContents":{},"timestamp":600,"project":"p","sessionId":"s"}"#
        );
        assert_eq!(latest_draft_since(&two, 400).as_deref(), Some("second"));
    }

    #[test]
    fn block_formats_pairs_and_flattens_newlines() {
        let b = clarifications_block(&[
            ("timer duration".into(), "30 s".into()),
            ("trigger\nbutton".into(), "MB4".into()),
        ]);
        assert_eq!(b, "\n\nClarifications: timer duration = 30 s; trigger button = MB4.");
    }

    #[test]
    fn block_empty_for_no_answers_and_skips_blank_answers() {
        assert_eq!(clarifications_block(&[]), "");
        assert_eq!(clarifications_block(&[("k".into(), "  ".into())]), "");
    }

    #[test]
    fn block_strips_non_bmp_chars() {
        // Emoji would type as 2 UTF-16 units but undo as 1 backspace — never let them through.
        let b = clarifications_block(&[("mood 😀".into(), "ok 🚀!".into())]);
        assert_eq!(b, "\n\nClarifications: mood = ok !.");
    }
}
