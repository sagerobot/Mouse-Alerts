use serde::{Deserialize, Serialize};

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
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => Category::Edit,
        "Read" | "Glob" | "Grep" => Category::Read,
        "WebFetch" | "WebSearch" => Category::Web,
        "AskUserQuestion" => Category::Ask,
        "" => Category::Wait,
        _ => Category::Tool,
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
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
    #[serde(default = "default_reduce_motion")]
    pub reduce_motion: bool,
    #[serde(default = "default_text_scale")]
    pub text_scale: f64,
    #[serde(default = "default_sound_enabled")]
    pub sound_enabled: bool,
    #[serde(default = "default_sound_only_when_away")]
    pub sound_only_when_away: bool,
    #[serde(default = "default_launch_at_login")]
    pub launch_at_login: bool,
    #[serde(default = "default_pause_on_alert")]
    pub pause_on_alert: bool,
    #[serde(default = "default_exit_fullscreen_on_alert")]
    pub exit_fullscreen_on_alert: bool,
    #[serde(default = "default_game_mode")]
    pub game_mode: bool,
    /// Leave Spotify playing when an alert pauses media (only video/other sessions get paused).
    #[serde(default = "default_keep_spotify_playing")]
    pub keep_spotify_playing: bool,
    /// When true (default), clicking a question option in the box answers it directly by
    /// synthesizing a keystroke to the live terminal picker (single-select single-question only).
    #[serde(default = "default_answer_from_box")]
    pub answer_from_box: bool,
    /// When true (default), silently drop the "Claude is waiting for you" Notification alert
    /// when it was raised only because Claude paused on a background task it started.
    #[serde(default = "default_suppress_on_background_tasks")]
    pub suppress_on_background_tasks: bool,
    /// Poll the experimental Codex Cloud CLI task list for attention-worthy state changes.
    #[serde(default = "default_codex_cloud_enabled")]
    pub codex_cloud_enabled: bool,
    #[serde(default = "default_theme_faithful")]
    pub theme_faithful: bool,
    #[serde(default = "default_sound_volume")]
    pub sound_volume: f64,
    #[serde(default = "default_sound_chime")]
    pub sound_chime: String,
    #[serde(default)]
    pub quick_reply: QuickReplyConfig,
}

/// The AI-suggestions endpoint (any OpenAI-compatible server; LM Studio by default).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AiConfig {
    #[serde(default = "default_ai_enabled")]
    pub enabled: bool,
    #[serde(default = "default_ai_base_url")]
    pub base_url: String,
    /// Empty = resolve via GET /v1/models (first entry).
    #[serde(default)]
    pub model: String,
    /// Sent as a Bearer token when non-empty. Stored plaintext (documented trade-off).
    #[serde(default)]
    pub api_key: String,
}

fn default_ai_enabled() -> bool { false }
fn default_ai_base_url() -> String { "http://localhost:1234/v1".to_string() }

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: default_ai_enabled(),
            base_url: default_ai_base_url(),
            model: String::new(),
            api_key: String::new(),
        }
    }
}

/// Benchmark-only judge endpoint. Empty base_url = judging unavailable.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct JudgeConfig {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
}

/// Prompt-clarifier ("enhance prompt") settings. (toml table `[quick_reply.enhance]`.)
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct EnhanceConfig {
    #[serde(default = "default_enhance_enabled")]
    pub enabled: bool,
    #[serde(default = "default_enhance_max_questions")]
    pub max_questions: usize,
}

fn default_enhance_enabled() -> bool { false }
fn default_enhance_max_questions() -> usize { 4 }

impl Default for EnhanceConfig {
    fn default() -> Self {
        Self { enabled: default_enhance_enabled(), max_questions: default_enhance_max_questions() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct QuickReplyRule {
    /// Case-insensitive substring to look for in Claude's last message.
    pub when_contains: String,
    /// Responses to surface when `when_contains` matches.
    pub responses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct QuickReplyConfig {
    #[serde(default = "default_qr_enabled")]
    pub enabled: bool,
    /// Which mouse side button triggers the palette: "mb4" or "mb5".
    #[serde(default = "default_qr_button")]
    pub button: String,
    /// Shown when no rule matches.
    #[serde(default = "default_qr_default")]
    pub default: Vec<String>,
    /// Trigger rules. (toml key is `[[quick_reply.rule]]`.)
    #[serde(default)]
    pub rule: Vec<QuickReplyRule>,
    /// AI suggestions endpoint. (toml table `[quick_reply.ai]`.)
    #[serde(default)]
    pub ai: AiConfig,
    /// Benchmark judge endpoint. (toml table `[quick_reply.judge]`.)
    #[serde(default)]
    pub judge: JudgeConfig,
    /// Prompt clarifier. (toml table `[quick_reply.enhance]`.)
    #[serde(default)]
    pub enhance: EnhanceConfig,
}

fn default_qr_enabled() -> bool { true }
fn default_qr_button() -> String { "mb5".to_string() }
fn default_qr_default() -> Vec<String> {
    vec!["sounds good".to_string(), "approved".to_string()]
}

impl Default for QuickReplyConfig {
    fn default() -> Self {
        Self {
            enabled: default_qr_enabled(),
            button: default_qr_button(),
            default: default_qr_default(),
            rule: Vec::new(),
            ai: AiConfig::default(),
            judge: JudgeConfig::default(),
            enhance: EnhanceConfig::default(),
        }
    }
}

/// Max options served from one extracted menu.
const MAX_OPTIONS: usize = 9;
/// Max chars per extracted option line (matches the AI-reply cap).
const MAX_OPTION_CHARS: usize = 80;

/// Parse `line` as a numbered option line — optional leading whitespace, a 1-2 digit
/// number, `.` or `)`, at least one whitespace char, then non-empty text — returning
/// the number.
fn option_number(line: &str) -> Option<u32> {
    let s = line.trim_start();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 2 {
        return None;
    }
    let mut rest = s[digits.len()..].chars();
    if !matches!(rest.next(), Some('.') | Some(')')) {
        return None;
    }
    let tail = rest.as_str();
    if !tail.starts_with(|c: char| c.is_whitespace()) || tail.trim().is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// If `current` holds a valid menu (>= 2 items, numbered sequentially from 1), it
/// replaces `best` — later valid blocks win. Always drains `current`.
fn flush_menu_block(current: &mut Vec<(u32, String)>, best: &mut Vec<String>) {
    let valid = current.len() >= 2
        && current.iter().enumerate().all(|(i, (n, _))| *n == i as u32 + 1);
    if valid {
        *best = current.iter().take(MAX_OPTIONS).map(|(_, t)| t.clone()).collect();
    }
    current.clear();
}

/// The numbered options of the LAST valid menu in `last_message`, or empty. Fenced
/// code blocks are stripped (an unclosed fence drops the rest), option lines are
/// grouped into contiguous blocks (any non-option line ends a block), and a block
/// is valid with >= 2 items numbered sequentially from 1. Each option is the full
/// trimmed line ("N. text" as written), truncated to 80 chars, at most 9 per menu.
pub fn extract_numbered_options(last_message: &str) -> Vec<String> {
    let mut best: Vec<String> = Vec::new();
    let mut current: Vec<(u32, String)> = Vec::new();
    let mut in_fence = false;
    for raw in last_message.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            in_fence = !in_fence;
            flush_menu_block(&mut current, &mut best);
            continue;
        }
        if in_fence {
            continue;
        }
        match option_number(raw) {
            Some(n) => current.push((n, line.chars().take(MAX_OPTION_CHARS).collect())),
            None => flush_menu_block(&mut current, &mut best),
        }
    }
    flush_menu_block(&mut current, &mut best);
    best
}

/// Resolve which responses to show. Numbered options extracted from the message come
/// first (they ARE the answer to a menu question); then every rule whose `when_contains`
/// is a case-insensitive substring of `last_message` contributes its `responses`
/// (unioned in rule order, de-duped — extracted options participate in the dedup).
/// `qr.default` is served only when there are neither options nor rule matches.
pub fn resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String> {
    let hay = last_message.to_lowercase();
    let mut out: Vec<String> = extract_numbered_options(last_message);
    for rule in &qr.rule {
        if !rule.when_contains.is_empty() && hay.contains(&rule.when_contains.to_lowercase()) {
            for r in &rule.responses {
                if !out.contains(r) {
                    out.push(r.clone());
                }
            }
        }
    }
    if out.is_empty() { qr.default.clone() } else { out }
}

fn default_suppress_in_vscode() -> bool {
    false
}

fn default_theme() -> String { "default".to_string() }

fn default_reduce_motion() -> bool { false }
fn default_text_scale() -> f64 { 1.0 }
fn default_sound_enabled() -> bool { true }
fn default_sound_only_when_away() -> bool { true }
fn default_launch_at_login() -> bool { true }
fn default_pause_on_alert() -> bool { true }
fn default_exit_fullscreen_on_alert() -> bool { false }
fn default_game_mode() -> bool { false }
fn default_keep_spotify_playing() -> bool { true }
fn default_answer_from_box() -> bool { true }
fn default_suppress_on_background_tasks() -> bool { true }
fn default_codex_cloud_enabled() -> bool { false }
fn default_theme_faithful() -> bool { false }
fn default_sound_volume() -> f64 { 0.6 }
fn default_sound_chime() -> String { "chime".to_string() }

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
            reduce_motion: default_reduce_motion(),
            text_scale: default_text_scale(),
            sound_enabled: default_sound_enabled(),
            sound_only_when_away: default_sound_only_when_away(),
            launch_at_login: default_launch_at_login(),
            pause_on_alert: default_pause_on_alert(),
            exit_fullscreen_on_alert: default_exit_fullscreen_on_alert(),
            game_mode: default_game_mode(),
            keep_spotify_playing: default_keep_spotify_playing(),
            answer_from_box: default_answer_from_box(),
            suppress_on_background_tasks: default_suppress_on_background_tasks(),
            codex_cloud_enabled: default_codex_cloud_enabled(),
            theme_faithful: default_theme_faithful(),
            sound_volume: default_sound_volume(),
            sound_chime: default_sound_chime(),
            quick_reply: QuickReplyConfig::default(),
        }
    }
}

impl Config {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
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

    #[test]
    fn settings_fields_default_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.reduce_motion, false);
        assert_eq!(c.text_scale, 1.0);
        assert_eq!(c.sound_enabled, true);
        assert_eq!(c.sound_only_when_away, true);
        assert_eq!(c.launch_at_login, true);
        // to_toml then from_toml preserves a changed value
        let mut c2 = Config::default();
        c2.text_scale = 1.3;
        c2.theme = "glass".into();
        let s = c2.to_toml().unwrap();
        let back = Config::from_toml(&s).unwrap();
        assert_eq!(back.text_scale, 1.3);
        assert_eq!(back.theme, "glass");
    }

    #[test]
    fn media_action_fields_default_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.pause_on_alert, true);
        assert_eq!(c.exit_fullscreen_on_alert, false);
        assert_eq!(c.game_mode, false);
        // Absent keys fall back to defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.pause_on_alert, true);
        assert_eq!(from_empty.exit_fullscreen_on_alert, false);
        assert_eq!(from_empty.game_mode, false);
        // Changed values survive a to_toml/from_toml round trip.
        let mut c2 = Config::default();
        c2.pause_on_alert = false;
        c2.exit_fullscreen_on_alert = true;
        c2.game_mode = true;
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert_eq!(back.pause_on_alert, false);
        assert_eq!(back.exit_fullscreen_on_alert, true);
        assert_eq!(back.game_mode, true);
    }

    #[test]
    fn keep_spotify_playing_defaults_true_and_round_trips() {
        assert_eq!(Config::default().keep_spotify_playing, true);
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.keep_spotify_playing, true);
        let mut c = Config::default();
        c.keep_spotify_playing = false;
        let s = c.to_toml().unwrap();
        let back = Config::from_toml(&s).unwrap();
        assert_eq!(back.keep_spotify_playing, false);
    }

    #[test]
    fn answer_from_box_defaults_true_and_round_trips() {
        assert_eq!(Config::default().answer_from_box, true);
        let from_empty: Config = toml::from_str("").unwrap();
        assert_eq!(from_empty.answer_from_box, true);
        let mut c = Config::default();
        c.answer_from_box = false;
        let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.answer_from_box, false);
    }

    fn qr() -> QuickReplyConfig {
        QuickReplyConfig {
            enabled: true,
            button: "mb5".into(),
            default: vec!["sounds good".into(), "approved".into()],
            rule: vec![QuickReplyRule {
                when_contains: "Subagent-Driven".into(),
                responses: vec!["1. Subagent".into()],
            }],
            ai: AiConfig::default(),
            judge: JudgeConfig::default(),
            enhance: EnhanceConfig::default(),
        }
    }

    #[test]
    fn resolve_falls_back_to_default_when_no_rule_matches() {
        assert_eq!(
            resolve_quick_replies("Here is a plain message", &qr()),
            vec!["sounds good".to_string(), "approved".to_string()]
        );
    }

    #[test]
    fn resolve_matches_rule_case_insensitively() {
        assert_eq!(
            resolve_quick_replies("Choose: 1. subagent-driven development", &qr()),
            vec!["1. Subagent".to_string()]
        );
    }

    #[test]
    fn resolve_unions_and_dedups_multiple_matching_rules() {
        let mut q = qr();
        q.rule.push(QuickReplyRule { when_contains: "development".into(), responses: vec!["1. Subagent".into(), "yes".into()] });
        // "Subagent-Driven development" matches both rules; "1. Subagent" appears once.
        assert_eq!(
            resolve_quick_replies("Subagent-Driven development", &q),
            vec!["1. Subagent".to_string(), "yes".to_string()]
        );
    }

    #[test]
    fn extracts_a_numbered_menu() {
        let msg = "Implementation complete. What would you like to do?\n\n1. Merge back to main locally\n2. Push and create a Pull Request\n3. Keep the branch as-is\n4. Discard this work\n\nWhich option?";
        assert_eq!(extract_numbered_options(msg), vec![
            "1. Merge back to main locally",
            "2. Push and create a Pull Request",
            "3. Keep the branch as-is",
            "4. Discard this work",
        ]);
    }

    #[test]
    fn extracts_paren_style_numbering() {
        assert_eq!(extract_numbered_options("Pick:\n1) fast\n2) safe"), vec!["1) fast", "2) safe"]);
    }

    #[test]
    fn ignores_numbered_lines_inside_code_fences() {
        let msg = "Steps I ran:\n```\n1. not an option\n2. also not\n```\nChoose:\n1. yes\n2. no";
        assert_eq!(extract_numbered_options(msg), vec!["1. yes", "2. no"]);
        // An unclosed fence swallows the rest of the message.
        assert!(extract_numbered_options("```\n1. a\n2. b").is_empty());
    }

    #[test]
    fn last_valid_menu_wins_but_not_an_invalid_fragment() {
        // A final menu beats an earlier numbered list in the same message.
        let msg = "What I did:\n1. wrote code\n2. ran tests\n\nNow choose:\n1. commit\n2. wait";
        assert_eq!(extract_numbered_options(msg), vec!["1. commit", "2. wait"]);
        // Wrapped-menu case: the trailing fragment starts at 3 (invalid), so the
        // earlier valid block [1, 2] serves.
        let wrapped = "1. merge\n2. push and create a\nPR with description\n3. keep\n4. discard";
        assert_eq!(extract_numbered_options(wrapped), vec!["1. merge", "2. push and create a"]);
    }

    #[test]
    fn rejects_lone_items_and_non_sequential_lists() {
        assert!(extract_numbered_options("only:\n1. single item").is_empty());
        assert!(extract_numbered_options("2. two\n3. three").is_empty());   // doesn't start at 1
        assert!(extract_numbered_options("1. one\n3. three").is_empty());   // gap
        assert!(extract_numbered_options("no numbers at all").is_empty());
        assert!(extract_numbered_options("").is_empty());
    }

    #[test]
    fn truncates_options_to_80_chars_and_caps_at_nine() {
        let long = format!("1. {}\n2. ok", "x".repeat(120));
        assert_eq!(extract_numbered_options(&long)[0].chars().count(), 80);
        let many: String = (1..=12).map(|i| format!("{i}. option {i}\n")).collect();
        assert_eq!(extract_numbered_options(&many).len(), 9);
    }

    #[test]
    fn resolve_puts_options_before_rule_matches_and_suppresses_defaults() {
        // The menu's first line also matches the "Subagent-Driven" rule, so the rule's
        // response appends AFTER the extracted options.
        let msg = "Choose:\n1. Subagent-Driven development\n2. Inline execution";
        assert_eq!(
            resolve_quick_replies(msg, &qr()),
            vec![
                "1. Subagent-Driven development".to_string(),
                "2. Inline execution".to_string(),
                "1. Subagent".to_string(),
            ]
        );
        // A menu with no rule match: options only — the default set is suppressed.
        assert_eq!(
            resolve_quick_replies("Pick one:\n1. red\n2. blue", &qr()),
            vec!["1. red".to_string(), "2. blue".to_string()]
        );
    }

    #[test]
    fn resolve_dedups_rule_responses_against_extracted_options() {
        let mut q = qr();
        q.rule.push(QuickReplyRule {
            when_contains: "pick".into(),
            responses: vec!["1. red".into(), "go".into()],
        });
        // "1. red" is already present as an extracted option; only "go" appends.
        assert_eq!(
            resolve_quick_replies("Pick:\n1. red\n2. blue", &q),
            vec!["1. red".to_string(), "2. blue".to_string(), "go".to_string()]
        );
    }

    #[test]
    fn config_default_suppresses_background_task_alerts() {
        assert!(Config::default().suppress_on_background_tasks);
    }

    #[test]
    fn codex_cloud_watcher_defaults_off() {
        assert!(!Config::default().codex_cloud_enabled);
        let from_empty = Config::from_toml("").unwrap();
        assert!(!from_empty.codex_cloud_enabled);
    }

    #[test]
    fn quick_reply_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.enabled, true);
        assert_eq!(c.quick_reply.button, "mb5");
        assert_eq!(c.quick_reply.default, vec!["sounds good".to_string(), "approved".to_string()]);
        // Absent from toml → defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.enabled, true);
        // Round trip a custom rule.
        let mut c2 = Config::default();
        c2.quick_reply.rule = vec![QuickReplyRule { when_contains: "X".into(), responses: vec!["y".into()] }];
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert_eq!(back.quick_reply.rule.len(), 1);
        assert_eq!(back.quick_reply.rule[0].when_contains, "X");
    }

    #[test]
    fn config_defaults_new_polish_keys() {
        let c = Config::default();
        assert_eq!(c.theme_faithful, false);
        assert_eq!(c.sound_volume, 0.6);
        assert_eq!(c.sound_chime, "chime");
    }

    #[test]
    fn ai_config_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.ai.enabled, false);
        assert_eq!(c.quick_reply.ai.base_url, "http://localhost:1234/v1");
        assert_eq!(c.quick_reply.ai.model, "");
        assert_eq!(c.quick_reply.ai.api_key, "");
        assert_eq!(c.quick_reply.judge.base_url, "");

        // Absent from TOML -> defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.ai.enabled, false);
        assert_eq!(from_empty.quick_reply.ai.base_url, "http://localhost:1234/v1");

        // Round-trip preserves values.
        let mut c2 = Config::default();
        c2.quick_reply.ai.enabled = true;
        c2.quick_reply.ai.model = "qwen3-8b".into();
        c2.quick_reply.judge.base_url = "https://example.test/v1".into();
        c2.quick_reply.judge.model = "gemini-2.5-flash".into();
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert!(back.quick_reply.ai.enabled);
        assert_eq!(back.quick_reply.ai.model, "qwen3-8b");
        assert_eq!(back.quick_reply.judge.model, "gemini-2.5-flash");
    }

    #[test]
    fn ai_config_parses_from_toml_tables() {
        let toml = r#"
[quick_reply.ai]
enabled = true
base_url = "http://localhost:11434/v1"
model = "llama3.1"

[quick_reply.judge]
base_url = "https://g.test/v1"
api_key = "sk-x"
"#;
        let c = Config::from_toml(toml).unwrap();
        assert!(c.quick_reply.ai.enabled);
        assert_eq!(c.quick_reply.ai.base_url, "http://localhost:11434/v1");
        assert_eq!(c.quick_reply.judge.api_key, "sk-x");
    }

    #[test]
    fn enhance_config_defaults_and_round_trip() {
        let c = Config::default();
        assert_eq!(c.quick_reply.enhance.enabled, false);
        assert_eq!(c.quick_reply.enhance.max_questions, 4);
        // Absent from TOML -> defaults.
        let from_empty = Config::from_toml("").unwrap();
        assert_eq!(from_empty.quick_reply.enhance.enabled, false);
        // Round-trip preserves values.
        let mut c2 = Config::default();
        c2.quick_reply.enhance.enabled = true;
        c2.quick_reply.enhance.max_questions = 2;
        let back = Config::from_toml(&c2.to_toml().unwrap()).unwrap();
        assert!(back.quick_reply.enhance.enabled);
        assert_eq!(back.quick_reply.enhance.max_questions, 2);
        // Parses from the TOML table form.
        let c3 = Config::from_toml("[quick_reply.enhance]\nenabled = true").unwrap();
        assert!(c3.quick_reply.enhance.enabled);
        assert_eq!(c3.quick_reply.enhance.max_questions, 4);
    }
}
