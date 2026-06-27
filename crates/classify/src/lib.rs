use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category { Git, Run, Edit, Read, Web, Ask, Wait, Tool }

impl Category {
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Git => "git",
            Category::Run => "run",
            Category::Edit => "edit",
            Category::Read => "read",
            Category::Web => "web",
            Category::Ask => "ask",
            Category::Wait => "wait",
            Category::Tool => "tool",
        }
    }
}

/// Map a tool (and, for Bash, its command text) to a display category.
pub fn category(tool: &str, detail: &str) -> Category {
    match tool {
        "Bash" => {
            let c = detail.trim_start().to_lowercase();
            if c == "git" || c.starts_with("git ") { Category::Git } else { Category::Run }
        }
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Category::Edit,
        "Read" | "Glob" | "Grep" => Category::Read,
        "WebFetch" | "WebSearch" => Category::Web,
        "AskUserQuestion" => Category::Ask,
        "" => Category::Wait,
        _ => Category::Tool,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default = "default_destructive")]
    pub destructive_patterns: Vec<String>,
    #[serde(default = "default_git")]
    pub git_patterns: Vec<String>,
    #[serde(default = "default_system")]
    pub system_patterns: Vec<String>,
    #[serde(default = "default_secret")]
    pub secret_patterns: Vec<String>,
    /// File-targeting tools whose `detail` is a path we range-check against the project dir.
    #[serde(default = "default_path_tools")]
    pub path_tools: Vec<String>,
    /// When true (default), suppress the box (defer to Claude's terminal prompt) while the
    /// focused window is the same project's VS Code window — you're already at the terminal,
    /// so the at-cursor box is redundant. Set to false to always show the box.
    #[serde(default = "default_suppress_in_vscode")]
    pub suppress_in_vscode: bool,
    /// Alert theme name: one of "default", "glass", "brutal", "terminal", "panel".
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_suppress_in_vscode() -> bool {
    false
}

fn default_theme() -> String { "default".to_string() }

fn default_destructive() -> Vec<String> {
    ["rm ", "rm -rf", "rmdir", "del ", "remove-item", "rd /s", "truncate"]
        .into_iter().map(String::from).collect()
}
fn default_git() -> Vec<String> {
    ["push --force", "push -f", "reset --hard", "git clean",
     "branch -d", "push --delete", "tag -d"]
        .into_iter().map(String::from).collect()
}
fn default_system() -> Vec<String> {
    ["npm install", "npm i ", "pip install", "cargo install", "winget install",
     "curl ", "invoke-webrequest", "iwr ", "sudo ", "reg add", "reg delete",
     "sc delete", "sc stop", "new-service"]
        .into_iter().map(String::from).collect()
}
fn default_secret() -> Vec<String> {
    [".env", ".credentials", "id_rsa", ".pem", ".key", "secrets"]
        .into_iter().map(String::from).collect()
}
fn default_path_tools() -> Vec<String> {
    ["Write", "Edit", "NotebookEdit"].into_iter().map(String::from).collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            destructive_patterns: default_destructive(),
            git_patterns: default_git(),
            system_patterns: default_system(),
            secret_patterns: default_secret(),
            path_tools: default_path_tools(),
            suppress_in_vscode: default_suppress_in_vscode(),
            theme: default_theme(),
        }
    }
}

impl Config {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub dangerous: bool,
    pub reasons: Vec<String>,
}

fn any_match(haystack: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| haystack.contains(&p.to_lowercase()))
}

pub fn classify(tool: &str, detail: &str, project_dir: &str, cfg: &Config) -> Classification {
    let hay = detail.to_lowercase();
    let mut reasons = Vec::new();

    if any_match(&hay, &cfg.destructive_patterns) {
        reasons.push("Destructive file operation".to_string());
    }
    if any_match(&hay, &cfg.git_patterns) {
        reasons.push("Git/remote danger".to_string());
    }
    if any_match(&hay, &cfg.system_patterns) {
        reasons.push("System / install / network".to_string());
    }
    if any_match(&hay, &cfg.secret_patterns) {
        reasons.push("Secret/credential path".to_string());
    }

    // Outside-project write check for path-targeting tools.
    if cfg.path_tools.iter().any(|t| t.eq_ignore_ascii_case(tool)) {
        let target = detail.to_lowercase().replace('/', "\\");
        let proj = project_dir.to_lowercase().replace('/', "\\");
        let proj_prefix = if proj.ends_with('\\') { proj.clone() } else { format!("{proj}\\") };
        let looks_absolute = target.contains(":\\") || target.starts_with("\\\\");
        if looks_absolute && target != proj && !target.starts_with(&proj_prefix) {
            reasons.push("Outside-project path".to_string());
        }
    }

    Classification { dangerous: !reasons.is_empty(), reasons }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config { Config::default() }
    const PROJ: &str = r"C:\Users\sager\Git Repos\Mouse Alerts";

    #[test]
    fn plain_test_command_is_normal() {
        let c = classify("Bash", "npm test", PROJ, &cfg());
        assert!(!c.dangerous, "reasons: {:?}", c.reasons);
    }

    #[test]
    fn rm_rf_is_destructive() {
        let c = classify("Bash", "rm -rf build", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Destructive")));
    }

    #[test]
    fn force_push_is_git_danger() {
        let c = classify("Bash", "git push --force origin main", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Git")));
    }

    #[test]
    fn npm_install_is_system() {
        let c = classify("Bash", "npm install left-pad", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("System")));
    }

    #[test]
    fn env_file_is_secret() {
        let c = classify("Write", r"C:\Users\sager\Git Repos\Mouse Alerts\.env", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Secret")));
    }

    #[test]
    fn write_outside_project_is_dangerous() {
        let c = classify("Write", r"C:\Windows\System32\drivers\etc\hosts", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    #[test]
    fn write_inside_project_is_normal() {
        let c = classify("Write", r"C:\Users\sager\Git Repos\Mouse Alerts\src\main.rs", PROJ, &cfg());
        assert!(!c.dangerous, "reasons: {:?}", c.reasons);
    }

    #[test]
    fn adjacent_directory_is_outside_project() {
        let c = classify("Write", r"C:\Users\sager\Git Repos\Mouse Alerts-evil\secret.txt", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    #[test]
    fn forward_slash_outside_path_is_dangerous() {
        let c = classify("Write", "C:/Windows/System32/drivers/etc/hosts", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    #[test]
    fn uppercase_custom_pattern_matches_lowercased_command() {
        let mut cfg = Config::default();
        cfg.destructive_patterns = vec!["Remove-Item".to_string()];
        let c = classify("Bash", "remove-item foo", PROJ, &cfg);
        assert!(c.dangerous);
    }

    #[test]
    fn partial_toml_inherits_other_category_defaults() {
        let cfg = Config::from_toml("destructive_patterns = [\"zap\"]").unwrap();
        // The one overridden category took effect:
        assert!(classify("Bash", "zap it", PROJ, &cfg).dangerous);
        // Other categories still have their defaults (git danger still detected):
        assert!(classify("Bash", "git push --force", PROJ, &cfg).dangerous);
        assert!(!cfg.git_patterns.is_empty());
    }

    #[test]
    fn from_toml_parses_a_full_config() {
        let toml = "destructive_patterns = [\"boom\"]\ngit_patterns = []\nsystem_patterns = []\nsecret_patterns = []\npath_tools = []";
        let cfg = Config::from_toml(toml).unwrap();
        assert_eq!(cfg.destructive_patterns, vec!["boom".to_string()]);
        assert!(cfg.git_patterns.is_empty());
    }

    #[test]
    fn config_theme_defaults_and_parses() {
        assert_eq!(Config::default().theme, "default");
        let cfg = Config::from_toml("theme = \"glass\"").unwrap();
        assert_eq!(cfg.theme, "glass");
    }

    #[test]
    fn category_maps_tools_and_git() {
        assert_eq!(category("Bash", "git push origin main").as_str(), "git");
        assert_eq!(category("Bash", "  GIT status ").as_str(), "git");
        assert_eq!(category("Bash", "npm test").as_str(), "run");
        assert_eq!(category("Write", "/p/a.rs").as_str(), "edit");
        assert_eq!(category("MultiEdit", "/p/a.rs").as_str(), "edit");
        assert_eq!(category("Read", "/p/a.rs").as_str(), "read");
        assert_eq!(category("Grep", "foo").as_str(), "read");
        assert_eq!(category("WebFetch", "https://x.com").as_str(), "web");
        assert_eq!(category("AskUserQuestion", "").as_str(), "ask");
        assert_eq!(category("", "").as_str(), "wait");
        assert_eq!(category("SomeMcpTool", "x").as_str(), "tool");
    }
}
