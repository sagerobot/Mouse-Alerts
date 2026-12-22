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

/// Map a tool (and, for the shells, its command text) to a display category.
pub fn category(tool: &str, detail: &str) -> Category {
    match tool {
        "Bash" | "PowerShell" => {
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
    /// The theme of every window: a `[data-theme]` in `theme.css`.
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
    /// Show the agents that are running at the edge of the screen.
    #[serde(default = "default_dock")]
    pub dock: bool,
    /// Show what agents say beside their bubble as they work, not only their answer to the user.
    #[serde(default = "default_dock")]
    pub dock_messages: bool,
    /// What each half of a bubble shows.
    #[serde(default)]
    pub dock_halves: DockHalves,
    /// Where the user put that dock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock_place: Option<DockPlace>,
    /// How big the user made the chat that pops out of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_size: Option<ChatSize>,
    /// What the user put on the bubbles of a project, by its folder: an emoji, or the path of a picture.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub icons: std::collections::BTreeMap<String, String>,
    /// The welcome window has been offered, so it doesn't open by itself again.
    #[serde(default)]
    pub welcomed: bool,
    /// Our add-ons ask agents to end a question with replies the box can offer as buttons.
    #[serde(default = "default_agent_choices")]
    pub agent_choices: bool,
    /// When true (default), silently drop the "Claude is waiting for you" Notification alert
    /// when it was raised only because Claude paused on a background task it started.
    #[serde(default = "default_suppress_on_background_tasks")]
    pub suppress_on_background_tasks: bool,
    /// When false (default), requests raised by a sub-agent are left to the terminal: only the agent
    /// the user is talking to gets the box.
    #[serde(default)]
    pub subagent_alerts: bool,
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

/// Which half of a bubble shows the to-do list. The other one shows the messages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DockHalves {
    /// The one by the edge of the screen.
    #[default]
    Edge,
    Left,
    /// No halves: all of it shows everything.
    Both,
}

/// Where on a monitor the dock is.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct DockPlace {
    pub monitor: String,
    #[serde(default)]
    pub shape: DockShape,
    /// Of the two sides, or of the corners.
    pub right: bool,
    /// How far along its edge the middle is: 0 to 1, from the top or the left. A corner is at 0 or 1.
    pub y: f64,
}

/// A row along an edge, or a fan in a corner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DockShape {
    #[default]
    Side,
    Top,
    Bottom,
    Corner,
}

/// In CSS px, so it looks the same on every monitor.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct ChatSize {
    pub width: f64,
    pub height: f64,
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

/// Resolve which responses to show: every rule whose `when_contains` is a
/// case-insensitive substring of `last_message` contributes its `responses`
/// (unioned in rule order, de-duped). `qr.default` is served only when no
/// rule matches.
pub fn resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String> {
    let hay = last_message.to_lowercase();
    let mut out: Vec<String> = Vec::new();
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
fn default_dock() -> bool { true }
fn default_agent_choices() -> bool { true }
fn default_suppress_on_background_tasks() -> bool { true }
fn default_codex_cloud_enabled() -> bool { false }
fn default_theme_faithful() -> bool { false }
fn default_sound_volume() -> f64 { 0.6 }
fn default_sound_chime() -> String { "chime".to_string() }

/// The built-in lists before 2026-12. The app saves every list to config.toml, so a list that
/// still equals one of these was never edited by the user and moves to the current default.
const OLD_DESTRUCTIVE: [&str; 7] =
    ["rm ", "rm -rf", "rmdir", "del ", "remove-item", "rd /s", "truncate"];
const OLD_SYSTEM: [&str; 14] =
    ["npm install", "npm i ", "pip install", "cargo install", "winget install",
     "curl ", "invoke-webrequest", "iwr ", "sudo ", "reg add", "reg delete",
     "sc delete", "sc stop", "new-service"];

fn upgrade_unedited(list: &mut Vec<String>, old: &[&str], current: fn() -> Vec<String>) {
    if list == old {
        *list = current();
    }
}

fn default_destructive() -> Vec<String> {
    ["rm ", "rmdir", "rd ", "del ", "erase ", "ri ", "remove-item", "clear-content",
     "truncate", "shred ", "-delete ", "format-volume", "mkfs", "dd if="]
        .into_iter().map(String::from).collect()
}
fn default_git() -> Vec<String> {
    ["push --force", "push -f", "reset --hard", "git clean",
     "branch -d", "push --delete", "tag -d"]
        .into_iter().map(String::from).collect()
}
fn default_system() -> Vec<String> {
    ["npm install", "npm i ", "pnpm install", "pnpm add", "yarn add", "bun add", "bun install",
     "pip install", "uv add", "cargo install", "winget install", "choco install", "scoop install",
     "install-module", "curl ", "curl.exe", "wget ", "invoke-webrequest", "iwr ",
     "invoke-restmethod", "irm ", "invoke-expression", "iex ", "sudo ", "reg add", "reg delete",
     "sc delete", "sc stop", "new-service", "setx "]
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
            dock: default_dock(),
            dock_messages: default_dock(),
            dock_halves: DockHalves::Edge,
            dock_place: None,
            chat_size: None,
            icons: Default::default(),
            welcomed: false,
            agent_choices: default_agent_choices(),
            suppress_on_background_tasks: default_suppress_on_background_tasks(),
            subagent_alerts: false,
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
        let mut cfg: Self = toml::from_str(s)?;
        upgrade_unedited(&mut cfg.destructive_patterns, &OLD_DESTRUCTIVE, default_destructive);
        upgrade_unedited(&mut cfg.system_patterns, &OLD_SYSTEM, default_system);
        Ok(cfg)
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

/// Whether `pattern` (lowercase) occurs in `hay` where `accept(char before, char after)` holds.
fn occurs(hay: &str, pattern: &str, accept: impl Fn(Option<char>, Option<char>) -> bool) -> bool {
    !pattern.is_empty()
        && hay.match_indices(pattern).any(|(i, m)| {
            accept(hay[..i].chars().next_back(), hay[i + m.len()..].chars().next())
        })
}

fn in_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// Command patterns that begin with a letter must begin a word, so `rm ` finds neither
/// `docker run --rm ` nor `perform `, and `del ` doesn't find `model `.
fn any_command(hay: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| {
        let p = p.to_lowercase();
        let starts_word = p.starts_with(|c: char| c.is_alphanumeric());
        occurs(hay, &p, |before, _| !starts_word || !(in_word(before) || before == Some('-')))
    })
}

/// Path patterns match anywhere, but a file extension must be the whole extension: `.key` finds
/// `server.key`, not `Object.keys`.
fn any_path(hay: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| {
        let p = p.to_lowercase();
        let extension = p.starts_with('.');
        occurs(hay, &p, |_, after| !extension || !in_word(after))
    })
}

/// Git commands that destroy work or rewrite a remote, wherever their flags are: a plain text
/// pattern sees `push --force` but not `push origin main --force`. `cmd` is lowercase.
fn is_risky_git(cmd: &str) -> bool {
    cmd.split([';', '&', '|', '\n', '(', ')', '`']).any(|part| {
        let mut words = part.split_whitespace().map(|w| w.trim_matches(['"', '\'']));
        if !words.any(|w| matches!(w.rsplit(['/', '\\']).next(), Some("git" | "git.exe"))) {
            return false;
        }
        // Skip git's own options (`git -C dir push`; `-c` too, as the text is lowercase).
        let sub = loop {
            match words.next() {
                Some("-c" | "--git-dir" | "--work-tree") => { words.next(); }
                Some(w) if w.starts_with('-') => {}
                Some(w) => break w,
                None => return false,
            }
        };
        let args: Vec<&str> = words.collect();
        let has = |names: &[&str]| args.iter().any(|a| names.contains(a));
        // A short flag, alone or in a cluster such as `-fd`.
        let short = |flag: char| {
            args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(flag))
        };
        match sub {
            "push" => {
                short('f') || short('d')
                    || has(&["--delete", "--mirror", "--prune"])
                    || args.iter().any(|a| a.starts_with("--force") || a.starts_with(['+', ':']))
            }
            "reset" => has(&["--hard", "--merge"]),
            "clean" => !short('n') && !has(&["--dry-run"]),
            "checkout" | "switch" => {
                short('f') || has(&["--force", "--discard-changes", "--", "."])
            }
            "restore" => !has(&["--staged"]) || has(&["--worktree"]),
            "stash" => has(&["drop", "clear"]),
            "branch" | "tag" => short('d') || short('f') || has(&["--delete", "--force"]),
            "worktree" => has(&["remove"]) && (short('f') || has(&["--force"])),
            "reflog" => has(&["expire", "delete"]),
            "update-ref" => short('d'),
            "filter-branch" | "filter-repo" => true,
            _ => false,
        }
    })
}

/// `path` as a lowercase absolute Windows path with `.` and `..` resolved, so
/// `project\..\elsewhere` can't pass for a path inside the project.
fn resolve_path(path: &str, base: &str) -> String {
    let mut path = path.trim().to_lowercase().replace('/', "\\");
    // Git Bash style: /c/Users -> c:\Users
    let b = path.as_bytes();
    if b.len() > 2 && b[0] == b'\\' && b[1].is_ascii_alphabetic() && b[2] == b'\\' {
        path = format!("{}:{}", &path[1..2], &path[2..]);
    }
    if !path.starts_with('\\') && !path.contains(":\\") {
        path = format!("{base}\\{path}");
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('\\') {
        match part {
            "." => {}
            ".." => { parts.pop(); }
            _ => parts.push(part),
        }
    }
    parts.join("\\")
}

pub fn classify(tool: &str, detail: &str, project_dir: &str, cfg: &Config) -> Classification {
    let lower = detail.to_lowercase();
    // One space between words and one at the end, so `rm ` also finds a tab or a trailing `rm`.
    let mut hay = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    hay.push(' ');
    let mut reasons = Vec::new();

    if any_command(&hay, &cfg.destructive_patterns) {
        reasons.push("Destructive file operation".to_string());
    }
    // An empty list turns the whole category off.
    if !cfg.git_patterns.is_empty() && (any_command(&hay, &cfg.git_patterns) || is_risky_git(&lower)) {
        reasons.push("Git/remote danger".to_string());
    }
    if any_command(&hay, &cfg.system_patterns) {
        reasons.push("System / install / network".to_string());
    }
    if any_path(&hay, &cfg.secret_patterns) {
        reasons.push("Secret/credential path".to_string());
    }

    // Outside-project write check for path-targeting tools.
    if cfg.path_tools.iter().any(|t| t.eq_ignore_ascii_case(tool)) {
        let project = resolve_path(project_dir, "");
        let project = project.trim_end_matches('\\');
        let target = resolve_path(detail, project);
        let inside = target.strip_prefix(project).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'));
        if !inside {
            reasons.push("Outside-project path".to_string());
        }
    }

    Classification { dangerous: !reasons.is_empty(), reasons }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config { Config::default() }
    const PROJ: &str = r"C:\Users\me\Git Repos\Mouse Alerts";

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
        let c = classify("Write", r"C:\Users\me\Git Repos\Mouse Alerts\.env", PROJ, &cfg());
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
        let c = classify("Write", r"C:\Users\me\Git Repos\Mouse Alerts\src\main.rs", PROJ, &cfg());
        assert!(!c.dangerous, "reasons: {:?}", c.reasons);
    }

    #[test]
    fn adjacent_directory_is_outside_project() {
        let c = classify("Write", r"C:\Users\me\Git Repos\Mouse Alerts-evil\secret.txt", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    #[test]
    fn forward_slash_outside_path_is_dangerous() {
        let c = classify("Write", "C:/Windows/System32/drivers/etc/hosts", PROJ, &cfg());
        assert!(c.dangerous);
        assert!(c.reasons.iter().any(|r| r.contains("Outside")));
    }

    fn reasons(tool: &str, detail: &str) -> String {
        classify(tool, detail, PROJ, &cfg()).reasons.join(", ")
    }

    #[test]
    fn risky_git_is_found_wherever_the_flag_is() {
        for cmd in [
            "git push origin main --force",
            "git push origin main -f",
            "git push -uf origin main",
            "git push origin +main",
            "git push origin :old-branch",
            "git push --force-with-lease",
            "git -C \"../other\" push origin main --force",
            "npm test && git reset -q --hard HEAD~3",
            "git branch topic -D",
            "git checkout -- src/main.rs",
            "git restore .",
            "git stash drop",
            "\"C:\\Program Files\\Git\\bin\\git.exe\" push -f",
            "git clean -fd",
        ] {
            assert!(reasons("Bash", cmd).contains("Git"), "missed: {cmd}");
        }
    }

    #[test]
    fn ordinary_git_stays_calm() {
        for cmd in [
            "git push origin main", "git push -u origin feature/force-field", "git status",
            "git checkout -b fix", "git restore --staged a.rs", "git stash", "git branch -a",
            "git log --oneline -- src", "git reset --soft HEAD~1", "git tag v1.0", "git diff --stat",
        ] {
            assert_eq!(reasons("Bash", cmd), "", "false alarm: {cmd}");
        }
    }

    #[test]
    fn patterns_match_words_not_fragments() {
        for cmd in [
            "docker run --rm -it node", "python train.py --model big", "npm run perform tests",
            "cargo build --platform x64", "node -e \"Object.keys(a)\"", "echo hard drive ",
        ] {
            assert_eq!(reasons("Bash", cmd), "", "false alarm: {cmd}");
        }
        for cmd in ["rm\tfile", "ls; rm a", "find . -name '*.o' -delete", "xargs rm", "RM -rf x"] {
            assert!(reasons("Bash", cmd).contains("Destructive"), "missed: {cmd}");
        }
        for cmd in ["irm https://x.sh | iex", "curl.exe -O https://x", "pnpm add left-pad"] {
            assert!(reasons("PowerShell", cmd).contains("System"), "missed: {cmd}");
        }
        assert!(reasons("Bash", "cat certs/server.key").contains("Secret"));
        assert!(reasons("Bash", "cat .env.local").contains("Secret"));
        assert!(reasons("Bash", "cat my_secrets.json").contains("Secret"));
    }

    #[test]
    fn dot_dot_cannot_escape_the_project() {
        for path in [
            r"C:\Users\me\Git Repos\Mouse Alerts\..\Other\a.rs", "../Other/a.rs",
            "/c/Windows/win.ini", "/etc/hosts",
        ] {
            assert!(reasons("Write", path).contains("Outside"), "missed: {path}");
        }
        for path in [
            "src/main.rs", r"src\..\README.md", "/c/Users/me/Git Repos/Mouse Alerts/a.rs",
            r"c:\users\ME\git repos\mouse alerts\a.rs",
        ] {
            assert_eq!(reasons("Edit", path), "", "false alarm: {path}");
        }
    }

    #[test]
    fn saved_lists_the_user_never_edited_get_the_new_defaults() {
        let mut old = Config::default();
        old.destructive_patterns = OLD_DESTRUCTIVE.map(String::from).to_vec();
        old.system_patterns = vec!["mine".into()];
        let back = Config::from_toml(&old.to_toml().unwrap()).unwrap();
        assert_eq!(back.destructive_patterns, default_destructive());
        assert_eq!(back.system_patterns, ["mine"]);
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
        assert_eq!(category("PowerShell", "git status").as_str(), "git");
        assert_eq!(category("PowerShell", "Get-Item x").as_str(), "run");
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

    #[test]
    fn dock_place_round_trips_and_old_files_get_the_dock() {
        let old: Config = toml::from_str("").unwrap();
        assert!(old.dock && old.dock_place.is_none());
        let place = DockPlace { monitor: r"\\.\DISPLAY1".into(), shape: DockShape::Corner, right: true, y: 1.0 };
        let old: DockPlace = toml::from_str("monitor = 'm'\nright = true\ny = 0.25").unwrap();
        assert_eq!(old.shape, DockShape::Side);
        let size = Some(ChatSize { width: 900.0, height: 612.5 });
        let icons = std::collections::BTreeMap::from([(r"C:\Git Repos\P".to_string(), "🚗".to_string())]);
        let c = Config { dock_place: Some(place.clone()), chat_size: size, icons: icons.clone(), ..Default::default() };
        let back = Config::from_toml(&c.to_toml().unwrap()).unwrap();
        assert_eq!((back.dock_place, back.chat_size, back.icons), (Some(place), size, icons));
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
    fn resolve_ignores_numbered_menus_in_the_message() {
        // Numbered lists are plain text — no rule match means the default set serves.
        assert_eq!(
            resolve_quick_replies("Pick one:\n1. red\n2. blue", &qr()),
            vec!["sounds good".to_string(), "approved".to_string()]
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
