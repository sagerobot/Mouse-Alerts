//! What a command is: heavy or not, what to remember it by, and what its agent says about it.

use std::collections::HashSet;

/// Heavy work, by what it takes of a PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Build,
    Test,
    Render,
    /// A game or another program that draws in a window of its own.
    Game,
    Install,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Large,
}

/// What the agent says about it, in a comment at its end: `# job: large, 10 min, rendering 40 animations`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hint {
    pub size: Option<Size>,
    pub secs: Option<u64>,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// `None`: nothing we know to be heavy.
    pub kind: Option<Kind>,
    /// The same for every run of the same thing: `cargo test`, `blender motion.py`, `node a.js + bash b.sh`.
    pub key: String,
    /// The keys of what it runs one after the other.
    pub parts: Vec<String>,
    pub hint: Hint,
}

/// These come before the program that does the work.
const WRAPPERS: [&str; 15] = [
    "npx", "bunx", "pnpx", "sudo", "time", "env", "call", "start", "exec", "nohup", "uv", "poetry", "pipenv", "corepack", "&",
];
/// Over in an instant, whatever they are given.
const LIGHT: [&str; 45] = [
    "cd", "pushd", "popd", "echo", "printf", "ls", "dir", "cat", "type", "head", "tail", "grep", "rg", "find", "git", "gh", "mkdir", "cp",
    "mv", "rm", "touch", "sleep", "pwd", "export", "set", "true", "test", "[", "wc", "sort", "sed", "awk", "jq", "which",
    "date", "cut", "uniq", "tr", "tee", "seq", "basename", "dirname", "hostname", "whoami", "source",
];

pub fn read(command: &str) -> Command {
    let (command, hint) = split_hint(command);
    let segments: Vec<Vec<String>> = segments(&without_heredocs(command)).into_iter().map(bare).filter(|s| !s.is_empty()).collect();
    let mut kinds = segments.iter().filter_map(|words| kind(words));
    // One with a window takes graphics memory too, so it stands for the whole line.
    let kind_of_all = kinds.clone().find(|kind| *kind == Kind::Game).or_else(|| kinds.next());
    let is_light = |words: &[String]| LIGHT.contains(&program(&words[0]).as_str());
    let mut parts: Vec<String> = Vec::new();
    for words in segments.iter().filter(|words| kind(words).is_some() || !is_light(words) && runs_script(words)) {
        let key = key(words);
        if !parts.contains(&key) {
            parts.push(key);
        }
    }
    if parts.is_empty() {
        parts.extend(segments.iter().find(|words| !is_light(words)).map(|words| key(words)));
    }
    Command { kind: kind_of_all, key: parts.join(" + ").chars().take(200).collect(), parts, hint }
}

/// Its work is in a file of its own, so it can be anything. What is typed out in the command differs each time.
fn runs_script(words: &[String]) -> bool {
    const SCRIPTS: [&str; 11] = [".py", ".js", ".mjs", ".cjs", ".ts", ".sh", ".ps1", ".bat", ".cmd", ".rb", ".pl"];
    let script = words.iter().skip_while(|w| w.starts_with('-')).take(3).find(|w| SCRIPTS.iter().any(|end| w.to_lowercase().ends_with(end)));
    script.is_some_and(|script| !script.contains(char::is_whitespace))
}

fn split_hint(command: &str) -> (&str, Hint) {
    let Some(at) = command.rfind("# job:") else { return (command, Hint::default()) };
    let said = command[at + 6..].lines().next().unwrap_or_default();
    let mut hint = Hint::default();
    let mut why = Vec::new();
    for part in said.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let lower = part.to_lowercase();
        let size = match lower.as_str() {
            "small" => Some(Size::Small),
            "medium" => Some(Size::Medium),
            "large" | "big" => Some(Size::Large),
            _ => None,
        };
        if hint.size.is_none() && size.is_some() {
            hint.size = size;
        } else if let Some(secs) = seconds(&lower).filter(|_| hint.secs.is_none()) {
            hint.secs = Some(secs);
        } else {
            why.push(part);
        }
    }
    hint.why = why.join(", ").chars().take(120).collect();
    (&command[..at], hint)
}

/// `about 10 min`, `1 hour`, `90s`. Nothing else may be in there, or it is part of the reason.
fn seconds(text: &str) -> Option<u64> {
    let text = text.trim_start_matches("about").trim_start_matches(['~', ' ']);
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let number: f64 = text[..end].parse().ok()?;
    let unit = match text[end..].trim() {
        "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hour" | "hours" => 3600.0,
        _ => return None,
    };
    Some((number * unit) as u64)
}

/// The words of a command or of a process's own command line, by which one is recognized in the other. Of a path only the
/// end counts: the folders are the same for all that a project runs.
pub fn words(command: &str) -> HashSet<String> {
    command.split(|c: char| c.is_whitespace() || "\"';|&()<>=".contains(c)).map(program).filter(|word| word.len() > 1).collect()
}

/// What is typed into a program (`python <<EOF` … `EOF`) is no command.
fn without_heredocs(command: &str) -> String {
    let mut left = String::with_capacity(command.len());
    let mut lines = command.lines();
    while let Some(line) = lines.next() {
        left.push_str(line);
        left.push('\n');
        let Some((_, after)) = line.split_once("<<").filter(|(_, after)| !after.starts_with('<')) else { continue };
        let end: String = after.trim_start_matches(['-', ' ']).trim_start_matches(['\'', '"', '\\'])
            .chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        // Without its end it is something else, like a shift.
        if !end.is_empty() && lines.clone().any(|l| l.trim() == end) {
            lines.by_ref().find(|l| l.trim() == end);
        }
    }
    left
}

/// Without where its output goes and its input comes from.
fn without_redirects(words: Vec<String>) -> Vec<String> {
    let mut words = words.into_iter();
    let mut left = Vec::new();
    while let Some(word) = words.next() {
        let operator = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if !operator.starts_with(['<', '>']) {
            left.push(word);
        } else if operator.trim_matches(['<', '>', '-']).is_empty() {
            words.next(); // the file
        }
    }
    left
}

/// The commands in a line of them, as words.
fn segments(command: &str) -> Vec<Vec<String>> {
    let mut all = vec![Vec::new()];
    let mut word = String::new();
    let mut quote = None;
    let mut quoted = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some('"') if c == '\\' && chars.peek() == Some(&'"') => word.extend(chars.next()),
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, quoted) = (Some(c), true),
            None if c == '#' && word.is_empty() && !quoted => while chars.next_if(|c| *c != '\n').is_some() {},
            None if c == '&' && (word.ends_with('>') || chars.peek() == Some(&'>')) => word.push(c), // 2>&1
            None if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')') => {
                if !word.is_empty() || quoted {
                    all.last_mut().unwrap().push(std::mem::take(&mut word));
                    quoted = false;
                }
                if matches!(c, '\n' | ';' | '|' | '&' | '(' | ')') {
                    all.push(Vec::new());
                }
            }
            None => word.push(c),
        }
    }
    if !word.is_empty() {
        all.last_mut().unwrap().push(word);
    }
    all.into_iter().map(without_redirects).collect()
}

/// Without what comes before the program itself.
fn bare(mut words: Vec<String>) -> Vec<String> {
    loop {
        let Some(first) = words.first() else { return words };
        let name = program(first);
        let is_setting = first.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || "_[]$+".contains(c)));
        if matches!(name.as_str(), "for" | "case" | "select" | "function" | "in" | "done" | "fi" | "esac") {
            return Vec::new(); // what it does comes after it
        } else if first.starts_with('$') && words.get(1).is_some_and(|w| w == "=") {
            words.drain(..2);
        } else if matches!(name.as_str(), "do" | "then" | "else" | "elif" | "if" | "while" | "until" | "{" | "}" | "!") || is_setting || first.is_empty() || first.starts_with('-') || WRAPPERS.contains(&name.as_str()) {
            words.remove(0);
        } else if name == "timeout" {
            words.drain(..2.min(words.len()));
        } else if (name == "uv" || name == "poetry") && words.get(1).is_some_and(|w| w == "run") {
            words.drain(..2);
        } else if name == "run" {
            words.remove(0); // of `uv run`
        } else if matches!(name.as_str(), "cmd" | "powershell" | "pwsh" | "bash" | "sh") {
            // The command they are given is one of its own.
            let Some(inner) = words.iter().skip(1).find(|w| w.contains(' ')) else { return words };
            return segments(inner).into_iter().map(bare).find(|w| !w.is_empty() && kind(w).is_some()).unwrap_or(words);
        } else {
            return words;
        }
    }
}

/// The file name of a program, without its ending.
fn program(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    [".exe", ".cmd", ".bat", ".ps1"].iter().find_map(|end| name.strip_suffix(end)).map(String::from).unwrap_or(name)
}

fn script_kind(name: &str) -> Option<Kind> {
    let name = name.to_lowercase();
    let is = |word: &str| name.split([':', '-', '_', '.']).any(|part| part == word);
    if is("test") || is("tests") || is("e2e") || is("bench") || is("check") {
        Some(Kind::Test)
    } else if is("build") || is("bundle") || is("release") || is("compile") {
        Some(Kind::Build)
    } else {
        None
    }
}

fn kind(words: &[String]) -> Option<Kind> {
    let name = program(&words[0]);
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let mut plain = args.iter().copied().filter(|a| !a.starts_with('-') && !a.starts_with('+'));
    let first = plain.next().unwrap_or_default();
    let has = |word: &str| args.contains(&word);
    let only_asks = has("--version") || has("--help") || has("-h") || has("-V");
    if only_asks {
        return None;
    }
    match name.as_str() {
        "cargo" => match first {
            "test" | "t" | "bench" | "nextest" => Some(Kind::Test),
            "build" | "b" | "run" | "r" | "check" | "c" | "clippy" | "doc" | "install" | "rustc" => Some(Kind::Build),
            "tauri" => (plain.next()? == "build").then_some(Kind::Build),
            _ => None,
        },
        "npm" | "pnpm" | "yarn" | "bun" => match first {
            "install" | "i" | "ci" | "add" | "update" => Some(Kind::Install),
            "" => (name == "yarn").then_some(Kind::Install),
            "run" | "exec" | "x" | "dlx" => {
                let rest: Vec<String> = words.iter().skip_while(|w| *w != first).skip(1).cloned().collect();
                let script = rest.iter().find(|w| !w.starts_with('-'))?;
                script_kind(script).or_else(|| if first == "run" { None } else { kind(&rest) })
            }
            other => script_kind(other),
        },
        "tauri" | "vite" | "next" | "nuxt" | "astro" | "electron-builder" | "turbo" | "nx" | "docker" | "podman" =>
            args.iter().find_map(|a| script_kind(a)),
        "tsc" | "webpack" | "rollup" | "msbuild" | "devenv" | "make" | "ninja" | "nmake" | "mvn" | "scons" | "pyinstaller" => Some(Kind::Build),
        "vitest" | "jest" | "pytest" | "playwright" | "mocha" | "cypress" | "ctest" | "tox" => Some(Kind::Test),
        "cmake" => has("--build").then_some(Kind::Build),
        "gradle" | "gradlew" | "dotnet" | "go" | "flutter" | "msbuildx" => match first {
            "run" | "publish" | "assemble" => Some(Kind::Build),
            other => script_kind(other),
        },
        "blender" | "ffmpeg" | "handbrakecli" | "aerender" => Some(Kind::Render),
        "python" | "python3" | "py" if has("-m") => {
            let module = args.iter().skip_while(|a| **a != "-m").nth(1)?;
            matches!(*module, "pytest" | "unittest").then_some(Kind::Test)
        }
        "node" if has("--test") => Some(Kind::Test),
        _ if name.contains("godot") || (matches!(name.as_str(), "node" | "python" | "python3" | "py") && first.to_lowercase().contains("godot")) =>
            Some(if has("--window") || (name.contains("godot") && !has("--headless")) { Kind::Game } else { Kind::Test }),
        _ if name == "unity" || name.starts_with("unrealeditor") => Some(if has("-batchmode") { Kind::Build } else { Kind::Game }),
        _ => None,
    }
}

fn key(words: &[String]) -> String {
    let name = program(&words[0]);
    let mut key = name.clone();
    let takes = if matches!(name.as_str(), "npm" | "pnpm" | "yarn" | "bun") { 2 } else { 1 };
    // Its script tells one Blender job from another.
    let script = words.iter().skip_while(|w| *w != "--python" && *w != "-P").nth(1);
    let plain = words[1..].iter().filter(|w| !w.starts_with('-') && !w.starts_with('+'));
    for word in script.into_iter().chain(plain.filter(|_| script.is_none()).take(takes)) {
        let word = word.rsplit(['/', '\\']).next().unwrap_or(word);
        key.push(' ');
        key.extend(word.to_lowercase().chars().take(40));
    }
    // The same script takes far more of the PC with a window than without.
    for flag in ["--window", "--import"] {
        if words.iter().any(|w| w == flag) {
            key.push(' ');
            key.push_str(flag);
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_work_is_recognized_however_it_is_started() {
        for (command, want, key) in [
            ("cargo test -p app", Kind::Test, "cargo test"),
            ("cd app && CARGO_BUILD_JOBS=4 npx tauri build --no-bundle 2>&1 | grep Built", Kind::Build, "tauri build"),
            ("npm run build", Kind::Build, "npm run build"),
            ("npm test", Kind::Test, "npm test"),
            ("pnpm exec vitest run", Kind::Test, "pnpm exec vitest"),
            ("npm ci", Kind::Install, "npm ci"),
            (r#""C:\Program Files\Blender Foundation\Blender 5.0\blender.exe" --background --python "C:/x/motion.py" -- a.json"#, Kind::Render, "blender motion.py"),
            ("node tools/godot/run.js --quick t_encounter", Kind::Test, "node run.js"),
            ("node tools/godot/run.js --window t_look", Kind::Game, "node run.js --window"),
            ("node tools/godot/run.js --import 2>&1 | tail -3", Kind::Test, "node run.js --import"),
            ("node tools/godot/run.js t_a && node tools/godot/run.js t_b --window", Kind::Game, "node run.js + node run.js --window"),
            ("node import_seed.js X; node tools/godot/run.js --import; node tools/godot/run.js --import; bash .tmp/film.sh 2>&1 | tail -3",
                Kind::Test, "node import_seed.js + node run.js --import + bash film.sh"),
            ("cargo test 2>&1 | python -c 'print(1)' && cat a.sh", Kind::Test, "cargo test"),
            ("for d in a b; do node tools/godot/run.js $d > $d.log 2>&1; done", Kind::Test, "node run.js"),
            ("out=$(node tools/godot/run.js t_a 2>&1); echo \"$out\" | cut -c1-9", Kind::Test, "node run.js"),
            ("timeout 60 python -m pytest tests", Kind::Test, "python pytest"),
            (r#"powershell -NoProfile -Command "cd x; dotnet build""#, Kind::Build, "dotnet build"),
            ("uv run pytest -q", Kind::Test, "pytest"),
        ] {
            let read = read(command);
            assert_eq!((read.kind, read.key.as_str()), (Some(want), key), "{command}");
        }
    }

    #[test]
    fn small_things_are_left_alone() {
        for command in [
            "git status", "ls -la", "cargo --version", "cargo fmt", "echo cargo build", "rg 'npm test' src", "npm run dev", "",
            "docker ps", "cat build.log", "git commit -m 'make tests && cargo build'",
        ] {
            assert_eq!(read(command).kind, None, "{command}");
        }
        assert_eq!(read("cd x && python train.py --epochs 3").key, "python train.py"); // to learn about
        assert_eq!(read("date +%T; python train.py | tee log").key, "python train.py");
        assert_eq!(read("git status").key, "");
    }

    #[test]
    fn pieces_of_a_script_are_no_programs() {
        for (command, key) in [
            ("# look.py\npython look.py", "python look.py"),
            ("python - <<'EOF'\nimport sys\ndef d(x): return x\nEOF\ngit status", "python"),
            ("cd x 2>&1 | cut -c1-3", ""),
            ("echo $((1<<3))\npython a.py", "python a.py"),
            ("p[a_b]=3; $dir = x.exe; python > out.txt b.py", "python b.py"),
            ("python -c \"print(\\\"a; b\\\")\"", "python print(\"a; b\")"),
            ("until grep -q ok log; do sleep 1; done", ""),
        ] {
            assert_eq!(read(command).key, key, "{command}");
        }
    }

    #[test]
    fn a_process_has_words_of_its_command() {
        let command = words("cd \"C:/x y/game\" && nohup node tools/godot/run.js t_a --window > .tmp/a.log 2>&1 &");
        let process = words(r#""C:\Program Files\nodejs\node.exe" tools/godot/run.js t_a --window"#);
        assert_eq!(command.intersection(&process).count(), 4);
        assert_eq!(command.intersection(&words(r#""C:\x y\game\python.exe" b.py"#)).count(), 0);
    }

    #[test]
    fn a_hint_is_read_in_any_order_and_never_needed() {
        let read = |c: &str| super::read(c).hint;
        assert_eq!(read("cargo test # job: large, about 10 min, all crates, and the app"),
            Hint { size: Some(Size::Large), secs: Some(600), why: "all crates, and the app".into() });
        assert_eq!(read("x # job: speed test, 1 hour"), Hint { size: None, secs: Some(3600), why: "speed test".into() });
        assert_eq!(read("cargo test"), Hint::default());
        assert_eq!(read("x # job:"), Hint::default());
    }
}
