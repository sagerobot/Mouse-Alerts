//! The add-ons that connect an agent to Mouse Alerts, each a folder of files that the agent loads by
//! itself: a Claude Code mod (carries replies; `claude-mod/`) and an OMP extension (carries
//! everything; `omp-extension/`).

use std::io;
use std::path::{Path, PathBuf};

/// Asks an agent to end with choices in the form the box turns into buttons (`gist.ts`).
pub const CHOICES_RULE: &str = "\
The user may read your final message in a small alert box with one-click reply buttons. When you end \
by asking them to decide or approve something, put the question last, followed by a numbered list of \
2 to 4 replies they could send, your recommendation first: each a few plain words that make sense on \
their own. Write nothing after the list. Leave the list out when you need no answer, or when a few \
words can't cover it. This is only for messages to the user, not for reports to another agent.";

/// `js` with the rule its agent should follow, if any.
fn with_rule(js: String, rule: Option<&str>) -> String {
    js.replace("\"__MOUSE_ALERTS_RULE__\"", &serde_json::Value::from(rule).to_string())
}

pub struct Addon {
    dir: PathBuf,
    files: Vec<(&'static str, String)>,
}

/// Same text whichever line endings git checked out.
fn text(s: &str) -> String {
    s.replace("\r\n", "\n")
}

impl Addon {
    /// Claude Code loads any plugin folder under `~/.claude/skills/`.
    pub fn claude(home: &Path, hook_exe: &str, rule: Option<&str>) -> Self {
        let exe = serde_json::Value::from(hook_exe).to_string();
        let register = text(include_str!("../../../claude-mod/hooks/register.js"))
            .replace("\"__MOUSE_ALERTS_HOOK__\"", &exe);
        Self {
            dir: home.join(".claude").join("skills").join("mouse-alerts"),
            files: vec![
                ("hooks/register.js", with_rule(register, rule)),
                ("hooks/hooks.json", text(include_str!("../../../claude-mod/hooks/hooks.json"))),
                (".claude-plugin/plugin.json", text(include_str!("../../../claude-mod/.claude-plugin/plugin.json"))),
            ],
        }
    }

    /// OMP loads any folder with an `index.js` under `~/.omp/agent/extensions/`.
    /// `jobs` is what every agent should know, sub-agents too; `rule` is about talking to the user.
    pub fn omp(home: &Path, rule: Option<&str>, jobs: Option<&str>) -> Self {
        Self {
            dir: home.join(".omp").join("agent").join("extensions").join("mouse-alerts"),
            files: vec![("index.js", with_rule(text(include_str!("../../../omp-extension/index.js")), rule)
                .replace("\"__MOUSE_ALERTS_JOBS__\"", &serde_json::Value::from(jobs).to_string()))],
        }
    }

    pub fn is_installed(&self) -> bool {
        self.dir.join(self.files[0].0).exists()
    }

    /// Installed, and exactly what this version of the app would install.
    pub fn is_current(&self) -> bool {
        self.files.iter().all(|(name, want)| {
            std::fs::read_to_string(self.dir.join(name)).is_ok_and(|have| have == *want)
        })
    }

    pub fn install(&self) -> io::Result<()> {
        for (name, text) in &self.files {
            let path = self.dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, text)?;
        }
        Ok(())
    }

    /// Delete the files we wrote, and the folders that leaves empty.
    pub fn remove(&self) -> io::Result<()> {
        for (name, _) in &self.files {
            match std::fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        for (name, _) in &self.files {
            // Fails, as it should, when something else is in there.
            let _ = std::fs::remove_dir(self.dir.join(name).parent().unwrap());
        }
        let _ = std::fs::remove_dir(&self.dir);
        Ok(())
    }

    /// After an app update or move, bring an already installed add-on up to date.
    pub fn refresh(&self) {
        if self.is_installed() && !self.is_current() {
            let _ = self.install();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\me\Git Repos\Mouse Alerts\mouse-alerts-hook.exe";

    fn home(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ma-addon-{name}-{}", std::process::id()))
    }

    #[test]
    fn install_update_and_remove_leave_other_files_alone() {
        let home = home("claude");
        let addon = Addon::claude(&home, EXE, None);
        addon.refresh();
        assert!(!home.exists()); // never installs unasked

        Addon::claude(&home, r"D:\old\mouse-alerts-hook.exe", None).install().unwrap();
        assert!(addon.is_installed() && !addon.is_current());
        addon.refresh();
        assert!(addon.is_current());
        let js = std::fs::read_to_string(addon.dir.join("hooks/register.js")).unwrap();
        assert!(js.contains(r#"const HOOK = "C:\\Users\\me\\Git Repos\\Mouse Alerts\\mouse-alerts-hook.exe";"#));

        std::fs::write(addon.dir.join("notes.txt"), "mine").unwrap();
        addon.remove().unwrap();
        assert!(!addon.dir.join("hooks").exists() && !addon.dir.join(".claude-plugin").exists());
        assert!(addon.dir.join("notes.txt").exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_rule_can_be_switched_on_and_off() {
        let home = home("rule");
        for (on, off, file) in [
            (Addon::claude(&home, EXE, Some(CHOICES_RULE)), Addon::claude(&home, EXE, None), "hooks/register.js"),
            (Addon::omp(&home, Some(CHOICES_RULE), None), Addon::omp(&home, None, None), "index.js"),
        ] {
            let js = || std::fs::read_to_string(on.dir.join(file)).unwrap();
            on.install().unwrap();
            assert!(js().contains("const RULE = \"The user may read") && !js().contains("__MOUSE_ALERTS"));
            off.refresh();
            assert!(js().contains("const RULE = null;"));
            on.refresh();
            assert!(on.is_current());
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn omp_extension_installs_beside_other_extensions() {
        let home = home("omp");
        let addon = Addon::omp(&home, None, None);
        let other = home.join(".omp/agent/extensions/other.ts");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "x").unwrap();
        addon.install().unwrap();
        assert!(addon.is_current());
        addon.remove().unwrap();
        assert!(!addon.dir.exists() && other.exists());
        std::fs::remove_dir_all(home).unwrap();
    }
}
