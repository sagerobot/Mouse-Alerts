use super::*;
use serde_json::json;
use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of its own, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("ma-transcript-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, lines: &[Value]) -> PathBuf {
        let file = self.0.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "").unwrap();
        add(&file, lines);
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn add(file: &Path, lines: &[Value]) {
    let mut file = std::fs::OpenOptions::new().append(true).open(file).unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap();
    }
}

/// An OMP line. `id` and `parent` make the tree.
fn omp(id: u32, parent: u32, message: Value) -> Value {
    json!({"type": "message", "id": id.to_string(), "parentId": parent.to_string(), "timestamp": format!("2026-01-01T00:00:{id:02}Z"), "message": message})
}
fn says(text: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "…"}, {"type": "text", "text": text}]})
}
fn asks(text: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": text}]})
}
fn call(id: &str, tool: &str, args: Value) -> Value {
    json!({"role": "assistant", "content": [{"type": "toolCall", "id": id, "name": tool, "arguments": args}]})
}
fn result(id: &str, tool: &str, more: Value) -> Value {
    let mut message = json!({"role": "toolResult", "toolCallId": id, "toolName": tool, "content": [{"type": "text", "text": "ok"}]});
    message.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    message
}

fn open(agent: Agent, file: &Path) -> Transcript {
    let mut t = Transcript::new(agent, file.into());
    t.update().unwrap();
    t
}
fn texts(t: &Transcript) -> Vec<&str> {
    t.conversation(0).1.into_iter().flatten().map(|i| i.text.as_str()).collect()
}
const EVER: SystemTime = SystemTime::UNIX_EPOCH;

#[test]
fn a_message_of_another_agent_shows_as_from_that_one() {
    let dir = Folder::new();
    let words = "Is it done?\n\n---\nI need it today.";
    let file = dir.write("s.jsonl", &[
        omp(1, 0, asks(&message_from("Bug fixer", words, "You are Shop.\n\nMore about it"))),
        omp(2, 1, call("c", "message_agent", json!({"to": "Lead", "text": "Yes"}))),
        omp(3, 2, says("-")),
        omp(4, 3, asks("[Message from me] hi")),
    ]);
    let t = open(Agent::Omp, &file);
    assert_eq!(texts(&t), [words, "Writing to Lead", "[Message from me] hi"]);
    assert_eq!(t.live().iter().map(|i| i.by.as_deref()).collect::<Vec<_>>(), [Some("Bug fixer"), None, None]);
}

#[test]
fn knows_how_long_the_conversation_is_remembered() {
    let of = |agent, usage: &[&str]| {
        let mut t = Transcript::new(agent, PathBuf::new());
        for (i, usage) in usage.iter().enumerate() {
            t.line(0, &format!(r#"{{"type":"assistant","id":"{i}","timestamp":"t{i}","message":{{"role":"assistant","content":[],"usage":{usage}}}}}"#));
        }
        t.cache().cloned()
    };
    let hour = r#"{"input":4,"output":10,"cacheRead":100,"cacheWrite":20,"cttl":{"ephemeral1h":20}}"#;
    assert_eq!(of(Agent::Omp, &[hour]), Some(Cache { at: "t0".into(), lasts: 3600, tokens: 134 }));
    let used = r#"{"input":4,"output":0,"cacheRead":120,"cacheWrite":0}"#;
    assert_eq!(of(Agent::Omp, &[hour, used]), Some(Cache { at: "t1".into(), lasts: 3600, tokens: 124 }));
    assert_eq!(of(Agent::Omp, &[used]), None); // another service, which doesn't say
    let claude = r#"{"input_tokens":2,"cache_creation_input_tokens":5,"cache_read_input_tokens":0,"output_tokens":1,"cache_creation":{"ephemeral_1h_input_tokens":0,"ephemeral_5m_input_tokens":5}}"#;
    assert_eq!(of(Agent::Claude, &[claude]).map(|c| c.lasts), Some(300));
}

#[test]
fn follows_an_omp_session_as_it_grows() {
    let dir = Folder::new();
    let file = dir.write("s.jsonl", &[
        json!({"type": "title", "title": "T"}),
        json!({"type": "session", "id": "x", "cwd": "C:\\Work"}),
        omp(1, 0, asks("Fix it")),
        omp(2, 1, says("On it.")),
        omp(3, 2, call("c1", "bash", json!({"command": "npm test\nmore", "i": "Running the tests"}))),
    ]);
    let mut t = open(Agent::Omp, &file);
    assert_eq!((texts(&t), t.cwd()), (vec!["Fix it", "On it.", "Running the tests"], "C:\\Work"));
    let g = t.glimpse(EVER);
    assert_eq!((g.now.unwrap().text.as_str(), g.said.as_deref()), ("Running the tests", Some("On it.")));

    let before = t.version();
    t.update().unwrap();
    assert_eq!(t.version(), before);
    add(&file, &[omp(4, 3, result("c1", "bash", json!({"isError": true}))), omp(5, 4, says("Done."))]);
    t.update().unwrap();
    assert_eq!(t.glimpse(EVER).now, None);
    let (all, changed) = t.conversation(before);
    let changed: Vec<_> = changed.into_iter().map(|i| i.map(|i| (i.text.as_str(), i.failed))).collect();
    assert!(!all);
    assert_eq!(changed, [None, None, Some(("Running the tests", true)), Some(("Done.", false))]);
}

#[test]
fn waits_for_the_rest_of_a_line_and_notices_a_rewritten_file() {
    let dir = Folder::new();
    let file = dir.write("s.jsonl", &[omp(1, 0, asks("One"))]);
    let mut t = open(Agent::Omp, &file);
    let whole = omp(2, 1, says("Two")).to_string();
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    f.write_all(whole[..40].as_bytes()).unwrap();
    t.update().unwrap();
    assert_eq!(texts(&t), ["One"]);
    f.write_all(format!("{}\n", &whole[40..]).as_bytes()).unwrap();
    t.update().unwrap();
    assert_eq!(texts(&t), ["One", "Two"]);

    let before = t.version();
    dir.write("s.jsonl", &[omp(1, 0, asks("Quite another thing, and longer than what was in there before it")), omp(2, 1, says("Yes, all of it is new, from the first line to the last one"))]);
    t.update().unwrap();
    assert!(t.conversation(before).0);
    assert_eq!(texts(&t).len(), 2);
}

#[test]
fn leaves_out_what_the_user_went_back_on() {
    let dir = Folder::new();
    let file = dir.write("s.jsonl", &[omp(1, 0, asks("A")), omp(2, 1, says("B")), omp(3, 2, asks("wrong")), omp(4, 3, says("wrong too"))]);
    let mut t = open(Agent::Omp, &file);
    let before = t.version();
    add(&file, &[omp(5, 2, asks("C"))]);
    t.update().unwrap();
    assert_eq!(texts(&t), ["A", "B", "C"]);
    assert!(t.conversation(before).0, "the page has to start over");
}

#[test]
fn a_finished_to_do_list_goes_once_the_user_moves_on() {
    let dir = Folder::new();
    let list = |a: &str, b: &str| json!({"details": {"phases": [{"name": "P", "tasks": [{"content": "One", "status": a}, {"content": "Two", "status": b}]}]}});
    let file = dir.write("s.jsonl", &[omp(1, 0, call("c", "todo", json!({}))), omp(2, 1, result("c", "todo", list("completed", "in_progress")))]);
    let mut t = open(Agent::Omp, &file);
    let todo = |text: &str, progress| Todo { text: text.into(), progress };
    assert_eq!(t.glimpse(EVER).todos, [todo("One", Progress::Done), todo("Two", Progress::Doing)]);
    add(&file, &[omp(3, 2, asks("And?"))]);
    t.update().unwrap();
    assert_eq!(t.glimpse(EVER).todos.len(), 2, "not finished yet");
    add(&file, &[omp(4, 3, result("d", "todo", list("completed", "abandoned")))]);
    t.update().unwrap();
    assert_eq!(t.glimpse(EVER).todos.len(), 2, "just finished");
    add(&file, &[omp(5, 4, asks("Next thing"))]);
    t.update().unwrap();
    assert_eq!(t.glimpse(EVER).todos, []);
}

#[test]
fn lists_the_omp_sub_agents_at_work() {
    let dir = Folder::new();
    let main = dir.write("s.jsonl", &[omp(1, 0, asks("Go"))]);
    let init = json!({"type": "session_init", "id": "1", "timestamp": "t0", "task": "Complete assignment thoroughly:\n\n# Target\nShape `rocks`.\nAll **six**."});
    let busy = [init, omp(3, 1, call("b", "bash", json!({"i": "Counting rocks"}))), omp(4, 3, says("Found six.")), omp(2, 4, call("c", "read", json!({"path": "src/rocks.gd:1-20"})))];
    dir.write("s/FrostRock2.jsonl", &busy);
    dir.write("s/changes.jsonl", &busy);
    dir.write("s/Exited.jsonl", &[omp(1, 0, says("Bye")), json!({"type": "custom", "customType": "session_exit", "id": "9"})]);
    dir.write("s/Reported.jsonl", &busy);
    std::fs::write(dir.0.join("s/Reported.md"), "Done").unwrap();
    let mut t = open(Agent::Omp, &main);
    let g = t.glimpse(EVER);
    assert_eq!(g.agents.iter().map(|a| (a.name.as_str(), a.now.as_ref().unwrap().text.as_str())).collect::<Vec<_>>(), [("Frost Rock 2", "Reading rocks.gd:1-20")]);
    let rock = &g.agents[0];
    assert_eq!((rock.task.as_str(), rock.since.as_str(), rock.said.as_deref()), ("Shape rocks. All six.", "t0", Some("Found six.")));
    assert_eq!(g.agents_done, 2);
    assert_eq!(g.finished.iter().map(|f| (f.name.as_str(), f.said.as_str())).collect::<std::collections::HashMap<_, _>>(),
        [("Exited", "Bye"), ("Reported", "Done")].into());
    // Of a process that is gone.
    assert_eq!(t.glimpse(SystemTime::now() + Duration::from_secs(60)).agents, []);
}

#[test]
fn shows_pictures_from_either_agent() {
    let dir = Folder::new();
    let homes = Homes { omp: dir.0.join("omp"), claude: dir.0.join("claude"), own: dir.0.join("own") };
    std::fs::create_dir_all(homes.omp.join("blobs")).unwrap();
    std::fs::write(homes.omp.join("blobs/ab12"), b"stored").unwrap();
    let image = |data: &str| json!({"type": "image", "data": data, "mimeType": "image/png"});
    let file = dir.write("s.jsonl", &[
        omp(1, 0, json!({"role": "user", "content": [{"type": "text", "text": "Look"}, image("aGVsbG8="), image("blob:sha256:ab12")]})),
        omp(2, 1, json!({"role": "user", "content": [image("blob:sha256:../../secret")]})),
    ]);
    let t = open(Agent::Omp, &file);
    let (_, items) = t.conversation(0);
    let get = |item: usize, n: usize| t.picture(&items[item].unwrap().pictures[n], &homes);
    assert_eq!((get(0, 0), get(0, 1), get(1, 0)), (Some(b"hello".to_vec()), Some(b"stored".to_vec()), None));

    let claude = dir.write("c.jsonl", &[
        json!({"type": "assistant", "uuid": "1", "message": {"role": "assistant", "id": "m", "content": [{"type": "tool_use", "id": "t", "name": "Read", "input": {"file_path": "a.png"}}]}}),
        json!({"type": "user", "uuid": "2", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": [{"type": "image", "source": {"type": "base64", "data": "aGk="}}]}]}}),
    ]);
    let t = open(Agent::Claude, &claude);
    let item = t.conversation(0).1[0].unwrap();
    assert_eq!((item.text.as_str(), t.picture(&item.pictures[0], &homes)), ("Reading a.png", Some(b"hi".to_vec())));
}

#[test]
fn reads_a_claude_session() {
    let dir = Folder::new();
    let line = |kind: &str, message: Value| json!({"type": kind, "uuid": "u", "timestamp": "t", "cwd": "C:\\P", "message": message});
    let reply = |id: &str, part: Value| line("assistant", json!({"role": "assistant", "id": id, "content": [part]}));
    let done = |call: &str, more: Value| json!({"type": "user", "uuid": "u", "toolUseResult": more, "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]}});
    let file = dir.write("s.jsonl", &[
        line("user", json!({"role": "user", "content": "<system-reminder>\nx\n</system-reminder>\nBuild it"})),
        line("user", json!({"role": "user", "content": "<task-notification>done</task-notification>"})),
        json!({"type": "user", "isMeta": true, "message": {"role": "user", "content": "caveat"}}),
        json!({"type": "user", "isSidechain": true, "message": {"role": "user", "content": "to a helper"}}),
        reply("m1", json!({"type": "text", "text": "Sure."})),
        line("user", json!({"role": "user", "content": "Like these\n\nI attached a picture. Open it with the Read tool: C:\\a.png\n\nI attached a picture. Open it with the Read tool: C:\\b.png"})),
        reply("m1", json!({"type": "tool_use", "id": "a", "name": "TaskCreate", "input": {"subject": "Plan"}})),
        reply("m1", json!({"type": "tool_use", "id": "b", "name": "TaskCreate", "input": {"subject": "Build"}})),
        reply("m1", json!({"type": "tool_use", "id": "x", "name": "TaskCreate", "input": {"subject": "Refused"}})),
        done("a", json!({"task": {"id": "7", "subject": "Plan"}})),
        done("x", json!("Error: No such tool available")),
        done("b", json!({"task": {"id": "8", "subject": "Build"}})),
        reply("m2", json!({"type": "tool_use", "id": "c", "name": "TaskUpdate", "input": {"taskId": "7", "status": "completed"}})),
        done("c", json!({})),
        json!({"type": "attachment", "timestamp": "t", "attachment": {"type": "queued_command", "commandMode": "prompt", "prompt": "Also this"}}),
        reply("m3", json!({"type": "tool_use", "id": "d", "name": "Bash", "input": {"command": "cargo build", "description": "Build the app"}})),
    ]);
    std::fs::create_dir_all(dir.0.join("s/subagents")).unwrap();
    for (n, about) in [("1", json!({"description": "Critic"})), ("2", json!({"description": "Old", "finished": true}))] {
        dir.write(&format!("s/subagents/agent-{n}.jsonl"), &[json!({"type": "assistant", "isSidechain": true, "message": {"role": "assistant", "id": "m", "content": [{"type": "tool_use", "id": "t", "name": "Grep", "input": {"pattern": "fn main"}}]}})]);
        std::fs::write(dir.0.join(format!("s/subagents/agent-{n}.meta.json")), about.to_string()).unwrap();
    }
    let mut t = open(Agent::Claude, &file);
    assert_eq!(texts(&t), ["Build it", "Sure.", "Like these", "Updating its to-do list", "Updating its to-do list", "Updating its to-do list", "Updating its to-do list", "Also this", "Build the app"]);
    assert_eq!(t.conversation(0).1[2].unwrap().pictures, ["C:\\a.png", "C:\\b.png"]);
    let g = t.glimpse(EVER);
    assert_eq!(g.now.unwrap().text, "Build the app");
    assert_eq!(g.todos, [Todo { text: "Plan".into(), progress: Progress::Done }, Todo { text: "Build".into(), progress: Progress::Todo }]);
    assert_eq!((g.agents[0].name.as_str(), g.agents[0].now.as_ref().unwrap().text.as_str(), g.agents_done), ("Critic", "Searching for fn main", 1));
    assert_eq!((helper_name(&file, "1").as_deref(), helper_name(&file, "9")), (Some("Critic"), None));
}

#[test]
fn finds_the_name_the_user_gave_a_chat() {
    let dir = Folder::new();
    let file = dir.write("a.jsonl", &[]);
    assert_eq!(title_of(&file), None);
    let long = format!(r#"{{"type":"user","text":"{}"}}"#, "x".repeat(40_000));
    std::fs::write(&file, [r#"{"type":"custom-title","customTitle":"Mine"}"#, &long, r#"{"type":"ai-title","aiTitle":"Its"}"#].join("\n")).unwrap();
    assert_eq!(title_of(&file).as_deref(), Some("Mine"));
}

#[test]
fn shows_commands_only_without_a_terminal() {
    let dir = Folder::new();
    let lines = |entry: &str| [
        json!({"type": "user", "entrypoint": entry, "message": {"role": "user", "content": "<command-name>/usage</command-name>\n<command-message>usage</command-message>\n<command-args>all</command-args>"}}),
        json!({"type": "system", "subtype": "local_command", "entrypoint": entry, "content": "<local-command-stdout>72% used</local-command-stdout>"}),
        json!({"type": "user", "entrypoint": entry, "message": {"role": "user", "content": "<local-command-stdout>Set model</local-command-stdout>"}}),
        json!({"type": "user", "entrypoint": entry, "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
        json!({"type": "user", "entrypoint": entry, "message": {"role": "user", "content": "Thanks"}}),
    ];
    assert_eq!(texts(&open(Agent::Claude, &dir.write("a.jsonl", &lines("sdk-cli")))), ["/usage all", "72% used", "Thanks"]);
    assert_eq!(texts(&open(Agent::Claude, &dir.write("b.jsonl", &lines("cli")))), ["Thanks"]);
}

#[test]
fn reads_names_as_words() {
    let names = ["FrostRock2", "Z1Foundation", "BenchmarkTui", "my_helper-3", "Scout"].map(spaced);
    assert_eq!(names, ["Frost Rock 2", "Z1 Foundation", "Benchmark Tui", "my helper 3", "Scout"]);
}

#[test]
fn finds_a_session_by_its_id_only() {
    let dir = Folder::new();
    let homes = Homes { omp: dir.0.join("omp"), claude: dir.0.join("claude"), own: dir.0.join("own") };
    let one = dir.write("omp/sessions/-P/2026-01-01T00_ab-12.jsonl", &[]);
    let two = dir.write("claude/projects/C--P/cd-34.jsonl", &[]);
    assert_eq!(homes.find("ab-12"), Some((Agent::Omp, one)));
    assert_eq!(homes.find("cd-34"), Some((Agent::Claude, two)));
    assert_eq!((homes.find("12"), homes.find(""), homes.find("../C--P/cd-34")), (None, None, None));
}

#[test]
fn a_step_tells_what_it_was_given_and_what_came_out() {
    let dir = Folder::new();
    let call = |id: &str, name: &str, args: Value| json!({"type": "toolCall", "id": id, "name": name, "arguments": args});
    let file = dir.write("s.jsonl", &[
        omp(1, 0, json!({"role": "assistant", "content": [
            call("a", "bash", json!({"command": "cargo test", "i": "Testing", "timeout": 60})), call("b", "edit", json!({"input": "x"}))]})),
        omp(2, 1, json!({"role": "toolResult", "toolCallId": "b", "toolName": "edit", "content": [{"type": "text", "text": "ok"}], "details": {"diff": "-a\n+b"}})),
    ]);
    let mut t = open(Agent::Omp, &file);
    assert_eq!(t.step(0), Some(Detail { input: "cargo test\ntimeout: 60".into(), output: None, diff: None }));
    assert_eq!(t.step(1), Some(Detail { input: "x".into(), output: Some("ok".into()), diff: Some("-a\n+b".into()) }));
    add(&file, &[omp(3, 2, json!({"role": "toolResult", "toolCallId": "a", "toolName": "bash", "content": [{"type": "text", "text": "x".repeat(30_000)}]}))]);
    t.update().unwrap();
    assert!(t.step(0).unwrap().output.unwrap().ends_with("… and more"));
    assert_eq!(t.step(2), None);

    let file = dir.write("c.jsonl", &[
        json!({"type": "assistant", "message": {"role": "assistant", "id": "m", "content": [{"type": "tool_use", "id": "q", "name": "Read", "input": {"file_path": "C:\\a.txt"}}]}}),
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "q", "content": "hello"}]}}),
    ]);
    let t = open(Agent::Claude, &file);
    assert_eq!(t.step(0), Some(Detail { input: "file_path: C:\\a.txt".into(), output: Some("hello".into()), diff: None }));
}

#[test]
fn lists_past_chats_newest_first_with_what_they_were_about() {
    let dir = Folder::new();
    let homes = Homes { omp: dir.0.join("omp"), claude: dir.0.join("claude"), own: dir.0.join("own") };
    let old = dir.write("omp/sessions/-P/2026-01-01T00_ab-12.jsonl", &[
        json!({"type": "title", "title": "Fix the build"}), json!({"type": "session", "id": "ab-12", "cwd": "C:\\P"}), omp(1, 0, asks("it fails")),
    ]);
    File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
    dir.write("omp/sessions/-P/2026-01-02T00_never-used.jsonl", &[json!({"type": "session", "id": "never-used", "cwd": "C:\\P"})]);
    dir.write("omp/sessions/-P/2026-01-01T00_ab-12/Helper.jsonl", &[omp(1, 0, asks("a helper's own"))]);
    dir.write("claude/projects/C--Q/cd-34.jsonl", &[
        json!({"type": "user", "cwd": "C:\\Q", "message": {"role": "user", "content": "<system-reminder>x</system-reminder>Plan a trip\nto Rome"}}),
        json!({"type": "ai-title", "aiTitle": "Trip to Rome"}),
    ]);
    let past = homes.past(10);
    let about: Vec<_> = past.iter().map(|p| (p.session.as_str(), p.cwd.as_str(), p.title.as_str(), p.first.as_str())).collect();
    assert_eq!(about, [("cd-34", "C:\\Q", "Trip to Rome", "Plan a trip to Rome"), ("ab-12", "C:\\P", "Fix the build", "it fails")]);
    assert_eq!(homes.past(1).len(), 1);
}

#[test]
fn an_answer_comes_after_the_message_it_is_to() {
    let dir = Folder::new();
    let file = dir.write("s.jsonl", &[omp(1, 0, asks("go on")), omp(2, 1, says("Old answer."))]);
    let mut t = open(Agent::Omp, &file);
    let from = t.extent();
    // It was still talking when the same words were sent again.
    add(&file, &[omp(3, 2, says("One more thing.")), omp(4, 3, asks("go on"))]);
    t.update().unwrap();
    assert!(t.answer_to("go on\n", from).is_none());
    add(&file, &[omp(5, 4, says("Going on.")), omp(6, 5, says("Done."))]);
    t.update().unwrap();
    assert_eq!(t.answer_to("go on\n", from).unwrap().text, "Going on.");
}
