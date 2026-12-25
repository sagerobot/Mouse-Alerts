//! What an agent is about to change in a file, to show with the question whether it may.

use serde_json::Value;

/// A whole new file can be long; the page scrolls, but nobody reads more than this.
const CHARS: usize = 20_000;

/// `new` against `old`, with `+`, `-` or a space in front of each line: one change, with a little around it.
pub fn diff(old: &str, new: &str) -> String {
    const AROUND: usize = 3;
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let before = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let after = old[before..].iter().rev().zip(new[before..].iter().rev()).take_while(|(a, b)| a == b).count();
    let end = old.len() - after;
    let line = |sign: char, l: &&str| format!("{sign}{l}");
    clip(old[before.saturating_sub(AROUND)..before].iter().map(|l| line(' ', l))
        .chain(old[before..end].iter().map(|l| line('-', l)))
        .chain(new[before..new.len() - after].iter().map(|l| line('+', l)))
        .chain(old[end..].iter().take(AROUND).map(|l| line(' ', l)))
        .collect::<Vec<_>>().join("\n"))
}

pub fn clip(diff: String) -> String {
    match diff.char_indices().nth(CHARS) {
        Some((end, _)) => format!("{}\n… and more", &diff[..end]),
        None => diff,
    }
}

/// What a tool of Claude Code does to a file, as `diff` has it; empty for one that changes none.
pub fn claude(tool: &str, input: &Value) -> String {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    match tool {
        "Edit" => diff(text("old_string"), text("new_string")),
        "Write" => diff(&std::fs::read_to_string(text("file_path")).unwrap_or_default(), text("content")),
        "NotebookEdit" => diff("", text("new_source")),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shows_what_changes_with_a_little_around_it() {
        assert_eq!(diff("a\nb\nc\nd\ne\nf", "a\nb\nc\nd\nX\nf"), " b\n c\n d\n-e\n+X\n f");
        assert_eq!(diff("", "one\ntwo"), "+one\n+two");
        assert_eq!(diff("a", "a"), " a");
        assert!(diff("", &"x\n".repeat(CHARS)).ends_with("… and more"));
    }

    #[test]
    fn knows_the_tools_that_change_files() {
        assert_eq!(claude("Edit", &json!({ "file_path": "a", "old_string": "1", "new_string": "2" })), "-1\n+2");
        let file = std::env::temp_dir().join(format!("ma-change-{}", std::process::id()));
        std::fs::write(&file, "old\nsame").unwrap();
        assert_eq!(claude("Write", &json!({ "file_path": file, "content": "new\nsame" })), "-old\n+new\n same");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(claude("Write", &json!({ "file_path": file, "content": "new" })), "+new");
        assert_eq!(claude("Bash", &json!({ "command": "ls" })), "");
    }
}
