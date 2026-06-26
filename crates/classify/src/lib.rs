use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub destructive_patterns: Vec<String>,
    pub git_patterns: Vec<String>,
    pub system_patterns: Vec<String>,
    pub secret_patterns: Vec<String>,
    /// File-targeting tools whose `detail` is a path we range-check against the project dir.
    pub path_tools: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            destructive_patterns: vec![
                "rm ", "rm -rf", "rmdir", "del ", "remove-item", "rd /s", "truncate",
            ].into_iter().map(String::from).collect(),
            git_patterns: vec![
                "push --force", "push -f", "reset --hard", "git clean",
                "branch -d", "branch -D", "push --delete", "tag -d",
            ].into_iter().map(String::from).collect(),
            system_patterns: vec![
                "npm install", "npm i ", "pip install", "cargo install", "winget install",
                "curl ", "invoke-webrequest", "iwr ", "sudo ", "reg add", "reg delete",
                "sc delete", "sc stop", "new-service",
            ].into_iter().map(String::from).collect(),
            secret_patterns: vec![
                ".env", ".credentials", "id_rsa", ".pem", ".key", "secrets",
            ].into_iter().map(String::from).collect(),
            path_tools: vec!["Write", "Edit", "NotebookEdit"].into_iter().map(String::from).collect(),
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
    patterns.iter().any(|p| haystack.contains(p.as_str()))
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
        let looks_absolute = detail.contains(":\\") || detail.starts_with("\\\\");
        if looks_absolute && !target.starts_with(&proj) {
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
}
