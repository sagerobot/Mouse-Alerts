//! Resolve a project's Peacock color (VS Code's per-workspace accent) from its
//! `.vscode/settings.json`, used to tint the alert's project band.

use serde_json::Value;

/// Strip JSONC syntax — `//` line comments, `/* */` block comments, and
/// trailing commas — from `src`, returning valid JSON.
///
/// Implemented as a single-pass byte state machine.  Double-quoted string
/// literals and backslash escapes are fully honoured: a `//` or `/*` that
/// appears *inside* a string value (e.g. a URL like `"https://example.com"`)
/// is **never** treated as a comment delimiter.
///
/// Trailing-comma semantics: a `,` is buffered rather than emitted
/// immediately.  If the first non-whitespace / non-comment token that follows
/// is `}` or `]` the comma is dropped; otherwise it is emitted first.
fn strip_jsonc(src: &str) -> String {
    #[derive(PartialEq)]
    enum State {
        Normal,
        InString,
        InLineComment,
        InBlockComment,
    }

    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out: Vec<u8> = Vec::with_capacity(len);
    let mut i = 0;
    let mut state = State::Normal;
    // A buffered comma: held until we know whether the next real token is
    // `}` / `]` (trailing — drop it) or something else (emit it first).
    let mut pending_comma = false;

    while i < len {
        match state {
            State::Normal => match bytes[i] {
                b'"' => {
                    if pending_comma {
                        out.push(b',');
                        pending_comma = false;
                    }
                    out.push(b'"');
                    state = State::InString;
                    i += 1;
                }
                b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                    // Line comment — leave pending_comma pending.
                    state = State::InLineComment;
                    i += 2;
                }
                b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                    // Block comment — leave pending_comma pending.
                    state = State::InBlockComment;
                    i += 2;
                }
                b',' => {
                    // Flush any earlier pending comma (two commas in a row
                    // would be a parse error anyway, but be safe).
                    if pending_comma {
                        out.push(b',');
                    }
                    pending_comma = true;
                    i += 1;
                }
                b'}' | b']' => {
                    // Closing bracket: drop any pending comma (it was trailing).
                    pending_comma = false;
                    out.push(bytes[i]);
                    i += 1;
                }
                b' ' | b'\t' | b'\n' | b'\r' => {
                    // Whitespace: emit for formatting fidelity, but keep the
                    // comma pending — it might still be trailing.
                    out.push(bytes[i]);
                    i += 1;
                }
                _ => {
                    if pending_comma {
                        out.push(b',');
                        pending_comma = false;
                    }
                    out.push(bytes[i]);
                    i += 1;
                }
            },
            State::InString => {
                if bytes[i] == b'\\' && i + 1 < len {
                    // Backslash escape: emit both bytes verbatim and skip past.
                    out.push(b'\\');
                    out.push(bytes[i + 1]);
                    i += 2;
                } else if bytes[i] == b'"' {
                    out.push(b'"');
                    state = State::Normal;
                    i += 1;
                } else {
                    // Any other byte (including multi-byte UTF-8 sequences)
                    // is copied through unchanged.
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            State::InLineComment => {
                if bytes[i] == b'\n' {
                    // Preserve the newline so line numbers stay meaningful.
                    out.push(b'\n');
                    state = State::Normal;
                }
                i += 1;
            }
            State::InBlockComment => {
                if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    state = State::Normal;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        }
    }

    // Invariant: we only ever copy bytes from the original valid-UTF-8 `src`
    // or push single ASCII bytes (<128).  Multi-byte UTF-8 sequences inside
    // string literals pass through intact, so `out` is always valid UTF-8.
    // `unwrap_or_default` keeps this infallible; a broken invariant would
    // simply yield `""`, which fails JSON parsing downstream.
    String::from_utf8(out).unwrap_or_default()
}

/// Parse a Peacock accent color from the text of a VS Code workspace
/// `settings.json` (which may be JSONC — comments and trailing commas are
/// stripped before parsing).
///
/// Looks for `"peacock.color"` first, then falls back to
/// `"workbench.colorCustomizations"` → `"titleBar.activeBackground"` →
/// `"activityBar.background"`.  Returns `None` when no recognised key is
/// present or the input cannot be parsed.
pub fn parse_peacock_color(json: &str) -> Option<String> {
    let cleaned = strip_jsonc(json);
    let v: Value = serde_json::from_str(&cleaned).ok()?;
    if let Some(c) = v.get("peacock.color").and_then(Value::as_str) {
        return Some(c.to_string());
    }
    let cc = v.get("workbench.colorCustomizations")?;
    for key in ["titleBar.activeBackground", "activityBar.background"] {
        if let Some(c) = cc.get(key).and_then(Value::as_str) {
            return Some(c.to_string());
        }
    }
    None
}

/// Read `<project_dir>/.vscode/settings.json` and extract a Peacock color if
/// present.  Returns `None` when the file is absent, unreadable, or contains
/// no recognised color key.
pub fn resolve(project_dir: &str) -> Option<String> {
    let path = std::path::Path::new(project_dir).join(".vscode").join("settings.json");
    let text = std::fs::read_to_string(path).ok()?;
    parse_peacock_color(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_peacock_color_key() {
        let j = r##"{ "peacock.color": "#42b883", "other": 1 }"##;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#42b883"));
    }

    #[test]
    fn falls_back_to_titlebar_then_activitybar() {
        let j = r##"{ "workbench.colorCustomizations": { "titleBar.activeBackground": "#112233" } }"##;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#112233"));
        let j2 = r##"{ "workbench.colorCustomizations": { "activityBar.background": "#445566" } }"##;
        assert_eq!(parse_peacock_color(j2).as_deref(), Some("#445566"));
    }

    #[test]
    fn none_when_absent_or_garbage() {
        assert_eq!(parse_peacock_color(r##"{ "x": 1 }"##), None);
        assert_eq!(parse_peacock_color("not json"), None);
    }

    #[test]
    fn parses_jsonc_with_comments_and_trailing_comma() {
        let j = "{\n  // accent\n  \"peacock.color\": \"#42b883\", /* trailing */\n}";
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#42b883"));
    }

    #[test]
    fn does_not_strip_slashes_inside_strings() {
        // A value containing `//` must survive sanitizing.
        let j = r##"{ "workbench.colorCustomizations": { "titleBar.activeBackground": "#abc//def" } }"##;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#abc//def"));
    }
}
