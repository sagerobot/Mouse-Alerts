//! Our tools for agents that aren't OMP, which has them in our extension: messages to other agents, the list of what the user asked for,
//! hiring, chats for one job, passing on the lead, and notes. The agent starts this program itself, as an MCP server: a line of
//! JSON per message, over its input and output.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use protocol::{AskedItem, Decision, HireCard, ModMessage, Newcomer, QuestionOption, QuestionSpec, Request, RequestKind, Response, Runs, StartCard, Told};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ClientOptions;

/// How to start this program for that: `--tools <session> <folder> <kind> [<file with its notes>]`.
pub const FLAG: &str = "--tools";
const KEEP: &str = "Keep it in this chat";
const NOT_NOW: &str = "Not now";
const NOTES_CHARS: usize = 8000;
/// An agent gives up on a tool after a few minutes. By then the user's choice comes as a message instead.
const PATIENCE: Duration = Duration::from_secs(100);
const ASK_AGAIN: Duration = Duration::from_secs(3);

struct Tools {
    session: String,
    /// The project's.
    folder: PathBuf,
    kind: String,
    notes: Option<PathBuf>,
}

pub fn run(mut args: impl Iterator<Item = String>) {
    let (Some(session), Some(folder), Some(kind)) = (args.next(), args.next(), args.next()) else { return };
    let tools = Arc::new(Tools { session, folder: crate::icons::root(Path::new(&folder)), kind, notes: args.next().map(PathBuf::from) });
    if let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
        runtime.block_on(serve(tools));
    }
}

async fn serve(tools: Arc<Tools>) {
    let mut asked = crate::host::lines(tokio::io::stdin());
    let (tx, mut answers) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let mut out = tokio::io::stdout();
    loop {
        tokio::select! {
            line = asked.recv() => {
                let Some(line) = line else { return };
                let Ok(call) = serde_json::from_slice::<Value>(&line) else { continue };
                if call["id"].is_null() {
                    continue;
                }
                let (tools, tx) = (tools.clone(), tx.clone());
                tokio::spawn(async move {
                    let answer = match tools.answer(&call).await {
                        Some(result) => json!({ "jsonrpc": "2.0", "id": call["id"], "result": result }),
                        None => json!({ "jsonrpc": "2.0", "id": call["id"], "error": { "code": -32601, "message": "not supported" } }),
                    };
                    let _ = tx.send(answer);
                });
            }
            Some(answer) = answers.recv() => {
                if out.write_all(format!("{answer}\n").as_bytes()).await.is_err() || out.flush().await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Send the app one message, and get its answer.
async fn converse<T: DeserializeOwned>(message: &impl Serialize) -> Option<T> {
    const BUSY: i32 = 231;
    const TRIES: u32 = 60;
    let mut tries = 0;
    let mut pipe = loop {
        match ClientOptions::new().open(protocol::PIPE_NAME) {
            Ok(pipe) => break pipe,
            Err(e) if e.raw_os_error() == Some(BUSY) && tries < TRIES => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(_) => return None,
        }
    };
    let mut frame = Vec::new();
    protocol::write_frame(&mut frame, message).ok()?;
    pipe.write_all(&frame).await.ok()?;
    let len = pipe.read_u32_le().await.ok()?;
    let mut answer = vec![0; len as usize];
    pipe.read_exact(&mut answer).await.ok()?;
    serde_json::from_slice(&answer).ok()
}

fn arg(args: &Value, key: &str) -> String {
    args[key].as_str().unwrap_or_default().trim().to_string()
}

/// Send the app something that gets a [`Told`]. `not`: what didn't happen when it doesn't answer.
async fn tell(message: &ModMessage, not: &str) -> Result<String, String> {
    let told: Told = converse(message).await.ok_or_else(|| format!("Mouse Alerts didn't answer, so {not}."))?;
    told.error.map_or(Ok(told.text), Err)
}

impl Tools {
    async fn answer(self: Arc<Self>, call: &Value) -> Option<Value> {
        match call["method"].as_str()? {
            "initialize" => Some(json!({
                "protocolVersion": call["params"]["protocolVersion"], "capabilities": { "tools": {} },
                "serverInfo": { "name": "Mouse Alerts", "version": env!("CARGO_PKG_VERSION") },
            })),
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({ "tools": self.list() })),
            "tools/call" => {
                let args = call["params"]["arguments"].clone();
                let said = match call["params"]["name"].as_str()? {
                    "message_agent" => self.say(&args).await,
                    "keep_notes" => self.keep(&args),
                    "suggest_agent" => self.suggest(&args).await,
                    "start_chat" => self.start_chat(&args).await,
                    "pass_lead" => self.pass_lead(&args).await,
                    "asked_list" => self.asked(&args).await,
                    other => Err(format!("There is no tool {other}.")),
                };
                let (text, failed) = match said { Ok(text) => (text, false), Err(text) => (text, true) };
                Some(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
            }
            _ => None,
        }
    }

    /// The words are those of our extension in OMP.
    fn list(&self) -> Vec<Value> {
        let texts = |args: &[(&str, &str)]| {
            let of: serde_json::Map<String, Value> = args.iter().map(|(k, about)| (k.to_string(), json!({ "type": "string", "description": about }))).collect();
            json!({ "type": "object", "properties": of, "required": args.iter().map(|(k, _)| k).collect::<Vec<_>>() })
        };
        // What it runs in, for a new agent or chat.
        let runs = |schema: &mut Value| {
            let own = &self.kind;
            schema["properties"]["program"] = json!({ "type": "string", "enum": ["omp", "claude", "codex", "opencode", "antigravity"],
                "description": format!("What it runs in, only when the user names one. Else {own}, as you do") });
            schema["properties"]["model"] = json!({ "type": "string", "description": "Only when the user names one, as they said it, like opus 5. Else it is the same as yours" });
            schema["properties"]["thinking"] = json!({ "type": "string", "description": "How hard it thinks, like low, medium, high or max, only when the user says so. Else it is the same as yours" });
        };
        let tool = |name: &str, about: &str, args: &[(&str, &str)]| json!({ "name": name, "description": about, "inputSchema": texts(args) });
        let mut agent = texts(&[("name", "One or two words the user would call it by, like Shop"), ("icon", "One emoji"),
            ("job", "What it is in charge of from now on. The first line is a short sentence that says it all; more lines are fine"),
            ("know", "What it needs to know from this chat: decisions, where things are, what is open. It hasn't read this chat")]);
        agent["properties"]["leads"] = json!({ "type": "boolean", "description": "It leads the project from now on. One at most, and only when the user wants that" });
        runs(&mut agent);
        let mut start = texts(&[("title", "What to call it: two to four words"),
            ("task", "All it needs to do the job, as it hasn't read this chat: the goal in the user's words, the files, what is not part of it, where to work, how to check it")]);
        runs(&mut start);
        let mut message = texts(&[("to", "Its name, or several with commas. If there is none like that you get the names"),
            ("text", "What it has to know or do. It hasn't read this chat")]);
        message["properties"]["later"] = json!({ "type": "boolean", "description": "It needn't wake up for this: it reads it when it works next" });
        let mut all = vec![
            json!({
                "name": "message_agent",
                "description": "Write to another agent of this project that has a chat of its own. It reads it at once, and wakes up for it if it sleeps. Use it to ask it something, pass on work, \
                    or report to the one that gave you yours; not for small talk or a thank-you. What you write in your own chat is for the user and reaches no agent.",
                "inputSchema": message,
            }),
            json!({
                "name": "suggest_agent",
                "description": "Offer the user a lasting agent of its own for a part of this project, or a whole team at once: they see one card, may change or leave out any of them, \
                    and choose between hiring and keeping the work in this chat. Each gets its own chat and bubble, keeps its job and notes from chat to chat, and you can write to each other. \
                    Use it right away when the user asks for an agent, to hire or put someone in charge of something, or to split the project up. \
                    Offer it by yourself only when the work will clearly go on for long, or come back often, AND the user will want to talk it through apart from this chat. \
                    For anything with a clear end, do the work here, with sub-agents if they help, and don't mention this. When in doubt, don't offer it.",
                "inputSchema": { "type": "object", "required": ["agents", "why"], "properties": {
                    "agents": { "type": "array", "minItems": 1, "maxItems": 8, "items": agent },
                    "why": { "type": "string", "description": "To the user, in a few plain words: why this is better than one chat" },
                } },
            }),
            json!({ "name": "start_chat", "inputSchema": start, "description": "Offer the user a chat of its own for one big or long job in this project that has an end: they see a card with the task, may change it, and click Start. \
                It works there on its own, reports to you with a message, and closes some time after it is done. Use it when the user asks for that, or when you lead the project and the \
                job would keep you busy for long. For something small, do it here. For an area that lasts, use suggest_agent." }),
            tool("pass_lead", "Offer the user to have another lasting agent of this project lead it from now on. They decide. Use it when they ask for that, or when you lead and most of the work is in that agent's area now.",
                &[("to", "Its name"), ("why", "To the user, in a few plain words")]),
            json!({
                "name": "asked_list",
                "description": "The list of what the user asked for in this project: who has it and how far it is. The user sees it, and all agents here share it. Add to it, change it, or read it with no items. \
                    Mostly the lead keeps it; others keep what they were given right.",
                "inputSchema": { "type": "object", "properties": { "items": { "type": "array", "items": { "type": "object", "properties": {
                    "id": { "type": "integer", "description": "Its number, to change it. Leave it out to add a new one" },
                    "text": { "type": "string", "description": "What the user wants, short and in their words" },
                    "who": { "type": "string", "description": "Who has it: the name of an agent, or me" },
                    "state": { "type": "string", "enum": ["open", "doing", "asks", "done", "dropped"], "description": "asks: it waits for the user. done: it was checked" },
                    "note": { "type": "string", "description": "How far it is, in a few words" },
                } } } } },
            }),
        ];
        if self.notes.is_some() {
            all.push(tool("keep_notes", "Replace your notes, which you get at the start of every new chat.",
                &[("text", "All of them: the old ones that still hold, and the new")]));
        }
        all
    }

    async fn say(&self, args: &Value) -> Result<String, String> {
        let later = args["later"].as_bool().unwrap_or_default();
        tell(&ModMessage::Say { session_id: self.session.clone(), to: arg(args, "to"), text: arg(args, "text"), later }, "it may not have been sent").await
    }

    async fn asked(&self, args: &Value) -> Result<String, String> {
        let items: Vec<AskedItem> = if args["items"].is_null() { Vec::new() } else { serde_json::from_value(args["items"].clone()).map_err(|e| e.to_string())? };
        tell(&ModMessage::Asked { session_id: self.session.clone(), items }, "the list is as it was").await
    }

    fn keep(&self, args: &Value) -> Result<String, String> {
        let file = self.notes.as_ref().ok_or("You have no notes.")?;
        let text = arg(args, "text");
        if text.chars().count() > NOTES_CHARS {
            return Err(format!("Too long: at most {NOTES_CHARS} characters."));
        }
        crate::store::replace(file, format!("{text}\n")).map_err(|e| e.to_string())?;
        Ok("Kept.".into())
    }

    async fn suggest(self: &Arc<Self>, args: &Value) -> Result<String, String> {
        let mut agents: Vec<Newcomer> = serde_json::from_value(args["agents"].clone()).map_err(|e| e.to_string())?;
        for (a, asked) in agents.iter_mut().zip(args["agents"].as_array().into_iter().flatten()) {
            a.runs = self.runs(asked);
        }
        if agents.is_empty() || agents.iter().any(|a| a.name.trim().is_empty() || a.job.trim().is_empty()) {
            return Err("Each needs a name and a job.".into());
        }
        let (this, why) = (self.clone(), arg(args, "why"));
        self.patiently("the agents you suggested", async move { this.hire(agents, why).await }).await
    }

    async fn start_chat(self: &Arc<Self>, args: &Value) -> Result<String, String> {
        let (title, task) = (arg(args, "title"), arg(args, "task"));
        if title.is_empty() || task.is_empty() {
            return Err("It needs a title and a task.".into());
        }
        let (this, runs) = (self.clone(), self.runs(args));
        self.patiently("the chat you suggested", async move {
            let folder = this.folder.to_string_lossy().into_owned();
            let card = StartCard { folder: folder.clone(), is_new: false, task: task.clone(), runs: runs.clone() };
            let mut request = this.question("start", &format!("Start a chat for this: {title}?"), format!("Start a chat for {title}?\n{task}"), ["Start", NOT_NOW]);
            request.start = Some(card);
            let mut answers = this.ask(&request).await.into_iter();
            match answers.next().unwrap_or_default().as_str() {
                "start" | "Start" => {}
                NOT_NOW => return Ok("The user doesn't want a chat for it now. Do it here, or leave it, as they say.".into()),
                words => return Ok(format!("Not started yet. The user says: {words}")),
            }
            let (_, task) = (answers.next(), answers.next().unwrap_or(task));
            let runs = answers.next().map_or(runs, |program| Runs { program, model: answers.next().unwrap_or_default(), level: answers.next().unwrap_or_default() });
            tell(&ModMessage::StartChat { session_id: this.session.clone(), folder, title, task, runs }, "it may not have started").await
        }).await
    }

    async fn pass_lead(self: &Arc<Self>, args: &Value) -> Result<String, String> {
        let (to, why) = (arg(args, "to").trim_start_matches('@').to_string(), arg(args, "why"));
        let this = self.clone();
        self.patiently("who leads", async move {
            let yes = format!("{to} leads");
            let request = this.question("lead", &format!("Should {to} lead from now on?"), format!("Should {to} lead this project from now on?\n{why}"), [&yes, "Leave it as it is"]);
            let answer = this.ask(&request).await.into_iter().next().unwrap_or_default();
            if answer != yes {
                return Ok(format!("The lead stays as it is. The user says: {answer}"));
            }
            tell(&ModMessage::PassLead { session_id: this.session.clone(), to }, "the lead stays as it is").await
        }).await
    }

    /// What the agent wants something new to run in. The app fills in what is left empty.
    fn runs(&self, args: &Value) -> Runs {
        let program = Some(arg(args, "program")).filter(|p| !p.is_empty()).unwrap_or_else(|| self.kind.clone());
        Runs { program, model: arg(args, "model"), level: arg(args, "thinking") }
    }

    /// What the user chooses comes back if they are quick, and else as a message. `what` the card is about.
    async fn patiently(&self, what: &'static str, choice: impl Future<Output = Result<String, String>> + Send + 'static) -> Result<String, String> {
        let mut choice = tokio::spawn(choice);
        if let Ok(done) = tokio::time::timeout(PATIENCE, &mut choice).await {
            return done.unwrap_or_else(|e| Err(e.to_string()));
        }
        let session_id = self.session.clone();
        tokio::spawn(async move {
            if let Ok(Ok(text) | Err(text)) = choice.await {
                let _: Option<Told> = converse(&ModMessage::Tell { session_id, text: format!("About {what}: {text}") }).await;
            }
        });
        Ok("The card is still open, so the user is thinking about it. Their choice comes as a message. Don't start on that work; end your turn now, without asking about it again.".into())
    }

    /// Have the user choose, and hire those they want. Returns what to tell the agent.
    async fn hire(&self, agents: Vec<Newcomer>, why: String) -> Result<String, String> {
        const STAY: &str = "Go on with it in this chat, with sub-agents if they help. Don't offer an agent for this again unless the user asks.";
        let yes = yes_to(&agents);
        let lines: Vec<String> = agents.iter().map(|a| format!("{} {}: {}", a.icon, a.name, a.job.lines().next().unwrap_or_default())).collect();
        let summary = if agents.len() > 1 { "This could use a team" } else { "This could use its own agent" };
        let mut request = self.question("hire", summary, format!("{yes}?\n{}\n{why}", lines.join("\n")), [&yes, KEEP]);
        let team = agents.iter().map(|a| HireCard { name: a.name.clone(), icon: a.icon.clone(), job: a.job.clone(), runs: a.runs.clone(), leads: a.leads, ..Default::default() }).collect();
        request.hire = Some(HireCard { why, team, ..Default::default() });
        let agents = match chosen(agents, self.ask(&request).await) {
            Ok(agents) => agents,
            Err(words) if words == KEEP => return Ok(format!("The user keeps it here. {STAY}")),
            Err(words) => return Ok(format!("Nobody was hired yet. The user says: {words}")),
        };
        let hire = ModMessage::HireTeam { session_id: self.session.clone(), folder: self.folder.to_string_lossy().into(), agents };
        let text = tell(&hire, "nobody was hired").await.map_err(|e| format!("Not hired: {e}"))?;
        Ok(format!("Hired. {text} They know what you passed on. That work is theirs now: leave it alone here, and tell them with `message_agent` when something you do touches it."))
    }

    fn question(&self, tool: &str, summary: &str, question: String, options: [&str; 2]) -> Request {
        Request {
            kind: RequestKind::Question, tool: tool.into(), summary: summary.into(), session_id: self.session.clone(), patient: true,
            project: self.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), project_dir: self.folder.to_string_lossy().into_owned(),
            questions: vec![QuestionSpec {
                question, options: options.map(|label| QuestionOption { label: label.into(), description: String::new() }).into(), ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// Show the user a card, for as long as it takes.
    async fn ask(&self, request: &Request) -> Vec<String> {
        loop {
            match converse::<Response>(request).await {
                Some(Response { decision: Decision::Allow, answers }) if !answers.is_empty() => return answers,
                _ => tokio::time::sleep(ASK_AGAIN).await, // the app was restarted
            }
        }
    }
}

fn yes_to(agents: &[Newcomer]) -> String {
    match agents {
        [one] => format!("Hire {}", one.name),
        all => format!("Hire all {}", all.len()),
    }
}

/// Who to hire, with what the user changed on the card; else what they said instead.
fn chosen(agents: Vec<Newcomer>, answers: Vec<String>) -> Result<Vec<Newcomer>, String> {
    let mut answers = answers.into_iter();
    let choice = answers.next().unwrap_or_default();
    if choice != "hire" {
        return if choice == yes_to(&agents) { Ok(agents) } else { Err(choice) };
    }
    /// One of them as `ask.ts` sends it. `at`: which one it was.
    #[derive(serde::Deserialize)]
    struct Kept { at: usize, #[serde(flatten)] now: Newcomer }
    let kept: Vec<Kept> = serde_json::from_str(&answers.next().unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(kept.into_iter().map(|k| Newcomer { know: agents.get(k.at).map(|a| a.know.clone()).unwrap_or_default(), ..k.now }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Vec<Newcomer> {
        ["Shop", "Snow"].map(|name| Newcomer { name: name.into(), icon: "🛒".into(), job: "All of it".into(), know: format!("about {name}"), ..Default::default() }).into()
    }

    #[test]
    fn hires_whom_the_user_agreed_to() {
        let all = |a: &[&str]| chosen(team(), a.iter().map(|s| s.to_string()).collect());
        assert_eq!(all(&["Hire all 2"]).unwrap(), team()); // from the box at the mouse
        let kept = all(&["hire", r#"[{"at":1,"icon":"🧪","name":"Slope","job":"Snow","program":"omp","model":"opus","level":"high","leads":true}]"#]).unwrap();
        assert_eq!(kept, [Newcomer { name: "Slope".into(), icon: "🧪".into(), job: "Snow".into(), know: "about Snow".into(), runs: Runs { program: "omp".into(), model: "opus".into(), level: "high".into() }, leads: true }]);
        assert_eq!(all(&[KEEP]).unwrap_err(), KEEP);
        assert_eq!(all(&["call it Store"]).unwrap_err(), "call it Store");
    }

    #[tokio::test]
    async fn has_notes_only_for_an_agent_that_stays() {
        let mut tools = Tools { session: "s".into(), folder: "C:\\Game".into(), kind: "antigravity".into(), notes: None };
        assert_eq!(tools.list().len(), 5);
        assert!(tools.keep(&json!({ "text": "x" })).is_err());
        let file = std::env::temp_dir().join(format!("notes-{}.md", uuid::Uuid::new_v4()));
        tools.notes = Some(file.clone());
        let tools = Arc::new(tools);
        let call = |text: String| json!({ "id": 1, "method": "tools/call", "params": { "name": "keep_notes", "arguments": { "text": text } } });
        assert_eq!(tools.clone().answer(&call("Bow is 12".into())).await.unwrap()["isError"], false);
        assert_eq!(tools.clone().answer(&call("x".repeat(NOTES_CHARS + 1))).await.unwrap()["isError"], true);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Bow is 12\n");
        std::fs::remove_file(file).unwrap();
        assert!(tools.answer(&json!({ "id": 1, "method": "resources/list" })).await.is_none());
    }
}
