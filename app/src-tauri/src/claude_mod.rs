//! Installs our Claude Code mod (see `claude-mod/`), which carries replies typed in the box back to
//! the session. Claude Code loads any plugin folder under `~/.claude/skills/` by itself.

use std::io;
use std::path::{Path, PathBuf};

const FILES: [(&str, &str); 3] = [
    (".claude-plugin/plugin.json", include_str!("../../../claude-mod/.claude-plugin/plugin.json")),
    ("hooks/hooks.json", include_str!("../../../claude-mod/hooks/hooks.json")),
    ("hooks/register.js", include_str!("../../../claude-mod/hooks/register.js")),
];

/// Where the mod lives, given the user's home folder.
pub fn dir(home: &Path) -> PathBuf {
    home.join(".claude").join("skills").join("mouse-alerts")
}

fn contents(hook_exe: &str) -> impl Iterator<Item = (&'static str, String)> + '_ {
    let quoted = serde_json::Value::from(hook_exe).to_string();
    FILES.into_iter().map(move |(name, text)| {
        // Same text whichever line endings git checked out.
        let text = text.replace("\r\n", "\n");
        (name, text.replace("\"__MOUSE_ALERTS_HOOK__\"", &quoted))
    })
}

/// Installed, and exactly what this version of the app would install for `hook_exe`.
pub fn is_current(dir: &Path, hook_exe: &str) -> bool {
    contents(hook_exe).all(|(name, text)| std::fs::read_to_string(dir.join(name)).is_ok_and(|t| t == text))
}

pub fn install(dir: &Path, hook_exe: &str) -> io::Result<()> {
    for (name, text) in contents(hook_exe) {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, text)?;
    }
    Ok(())
}

/// Delete the files we wrote, and the folders that leaves empty.
pub fn remove(dir: &Path) -> io::Result<()> {
    for (name, _) in FILES {
        match std::fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    for folder in [dir.join(".claude-plugin"), dir.join("hooks"), dir.to_path_buf()] {
        let _ = std::fs::remove_dir(folder); // fails, as it should, when something else is in it
    }
    Ok(())
}

/// After an app update or move, bring an already installed mod up to date.
pub fn refresh(dir: &Path, hook_exe: &str) {
    if dir.join("hooks/register.js").exists() && !is_current(dir, hook_exe) {
        let _ = install(dir, hook_exe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\sager\Git Repos\Mouse Alerts\mouse-alerts-hook.exe";

    #[test]
    fn install_update_and_remove_leave_other_files_alone() {
        let root = std::env::temp_dir().join(format!("ma-mod-{}", std::process::id()));
        let dir = root.join("mouse-alerts");
        refresh(&dir, EXE);
        assert!(!dir.exists()); // never installs unasked

        install(&dir, r"D:\old\mouse-alerts-hook.exe").unwrap();
        assert!(!is_current(&dir, EXE));
        refresh(&dir, EXE);
        assert!(is_current(&dir, EXE));
        let js = std::fs::read_to_string(dir.join("hooks/register.js")).unwrap();
        assert!(js.contains(r#"const HOOK = "C:\\Users\\sager\\Git Repos\\Mouse Alerts\\mouse-alerts-hook.exe";"#));

        std::fs::write(dir.join("notes.txt"), "mine").unwrap();
        remove(&dir).unwrap();
        assert!(!dir.join("hooks").exists());
        assert!(dir.join("notes.txt").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
