//! Files and folders that a chat mentions: found, so that they become links, and shown in Explorer.

use serde::Serialize;
use std::path::{absolute, Component, Path, PathBuf, Prefix};
use std::process::Command;
use tauri::{AppHandle, Manager};

/// Longer than this no path is.
const MOST_CHARS: usize = 400;

/// `Place` in `markdown.ts`. `length`: how much of the text names it, as JavaScript counts.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    path: String,
    length: usize,
    is_folder: bool,
}

/// `named` as a whole path, if it is there. Agents write it, so it must be on a drive: only looking at
/// `\\server\x` would send the user's Windows login to that server.
fn there(folder: &Path, named: &str) -> Option<PathBuf> {
    let on_drive = |path: &Path| matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    let named = named.strip_prefix("file:///").unwrap_or(named);
    let whole = match named.strip_prefix("~/").or(named.strip_prefix("~\\")) {
        Some(rest) => dirs::home_dir()?.join(rest),
        None => folder.join(named),
    };
    let whole = on_drive(&whole).then(|| absolute(whole).ok())??;
    (on_drive(&whole) && whole.exists()).then_some(whole)
}

/// The file or folder that `text` begins with, the longest one: names can have spaces, and the sentence goes on after it.
fn find(folder: &Path, text: &str) -> Option<Place> {
    let end = text.char_indices().nth(MOST_CHARS).map_or(text.len(), |(at, _)| at);
    let ends = text[..end].char_indices().filter(|(_, c)| c.is_whitespace()).map(|(at, _)| at).chain([end]).collect::<Vec<_>>();
    ends.into_iter().rev().find_map(|end| {
        let whole = text[..end].trim_end();
        let bare = whole.trim_end_matches(|c| ".,;:!?*_)]}'\"".contains(c));
        [whole, bare].into_iter().find_map(|named| {
            // `lib.rs:12`, `lib.rs:12-20` and `lib.rs:12:3` name the file too.
            let file = named.trim_end_matches(|c: char| c.is_ascii_digit() || ":-".contains(c));
            let file = if named[file.len()..].starts_with(':') { file } else { named };
            if !file.contains(['/', '\\']) {
                return None;
            }
            let path = there(folder, file)?;
            Some(Place { is_folder: path.is_dir(), path: path.to_string_lossy().into_owned(), length: named.encode_utf16().count() })
        })
    })
}

/// The file or folder that `text` begins with, in the chat of `session` or in the `alert` in the box.
#[tauri::command]
pub async fn find_place(app: AppHandle, session: Option<String>, alert: Option<u64>, text: String) -> Option<Place> {
    let folder = match (session, alert) {
        (Some(session), _) => crate::icons::folder_of(&app, &session).await.unwrap_or_default(),
        (None, alert) => app.state::<crate::presenter::Pending>().project_dir(alert?),
    };
    tauri::async_runtime::spawn_blocking(move || find(folder.as_ref(), &text)).await.ok()?
}

/// Open a folder in Explorer, or the one a file is in, with the file selected. The file itself is never opened: an agent
/// named it, and it could be a program.
#[tauri::command]
pub fn show_place(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let path = there(Path::new(""), &path).ok_or("It isn't there any more.")?;
    let what = if path.is_dir() { "" } else { "/select," };
    Command::new("explorer.exe").raw_arg(format!("{what}\"{}\"", path.display())).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_text_begins_with() {
        let dir = std::env::temp_dir().join(format!("ma-places-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("My Game/src")).unwrap();
        std::fs::write(dir.join("My Game/src/lib.rs"), "x").unwrap();
        let at = |text: &str| find(&dir, text).map(|p| (p.path.strip_prefix(&*dir.to_string_lossy()).unwrap().to_string(), p.length, p.is_folder));
        let lib = r"\My Game\src\lib.rs".to_string();
        assert_eq!(at("My Game/src"), Some((r"\My Game\src".into(), 11, true)));
        assert_eq!(at("My Game/src/lib.rs:12-20"), Some((lib.clone(), 24, false)));
        assert_eq!(at("My Game/src/lib.rs, and more. Yes"), Some((lib.clone(), 18, false)));
        let whole = format!("{}\\My Game\\src\\lib.rs", dir.display());
        assert_eq!(at(&format!("{whole}) is it")), Some((lib, whole.encode_utf16().count(), false)));
        // Not a part of a path that isn't there, no single word, and nothing on another computer.
        for text in ["My Game/src/gone.rs", "src", "", "and/or", r"\\localhost\c$\Windows", "//localhost/c$/Windows", "file://///localhost/c$"] {
            assert_eq!(at(text), None, "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
