//! Our tools for agents that aren't OMP, which has them in our extension: the group chat, hiring and notes. The agent
//! starts this program itself, as an MCP server: a line of JSON per message, over its input and output.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use protocol::{Decision, HireCard, ModMessage, QuestionOption, QuestionSpec, Request, RequestKind, Response, Told};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ClientOptions;

/// How to start this program for that: `--tools <session> <folder> <kind> [<file with its notes>]`.
pub const FLAG: &str = "--tools";
const KEEP: &str = "Keep it in this chat";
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
                    "group_chat" => self.say(&args).await,
                    "keep_notes" => self.keep(&args),
                    "suggest_agent" => self.suggest(&args).await,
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
        let tool = |name: &str, about: &str, args: &[(&str, &str)]| {
            let of: serde_json::Map<String, Value> = args.iter().map(|(k, about)| (k.to_string(), json!({ "type": "string", "description": about }))).collect();
            json!({ "name": name, "description": about, "inputSchema": { "type": "object", "properties": of, "required": args.iter().map(|(k, _)| k).collect::<Vec<_>>() } })
        };
        let mut all = vec![
            tool("group_chat", "Post in the group chat with the user and the other agents of this project. Only after a message that begins with \
                [Group chat], which says how, or when your instructions name the others.",
                &[("text", "Short. @Name has that agent read it and work")]),
            tool("suggest_agent", "Offer the user a lasting agent of its own for a part of this project: they see a card and choose between hiring it \
                and keeping the work in this chat. It gets its own chat and bubble, keeps its job and notes from chat to chat, and shares a group chat with you. \
                Use it right away when the user asks for an agent, or to hire or put someone in charge of something. \
                Offer it by yourself only when the work will clearly go on for long, or come back often, AND the user will want to talk it through apart from this chat. \
                For anything with a clear end, do the work here, with sub-agents if they help, and don't mention this. When in doubt, don't offer it.",
                &[("name", "One or two words the user would call it by, like Shop"), ("icon", "One emoji"),
                  ("job", "What it is in charge of from now on. The first line is a short sentence that says it all; more lines are fine"),
                  ("why", "To the user, in a few plain words: why its own agent"),
                  ("know", "What it needs to know from this chat: decisions, where things are, what is open. It hasn't read this chat")]),
        ];
        if self.notes.is_some() {
            all.push(tool("keep_notes", "Replace your notes, which you get at the start of every new chat.",
                &[("text", "All of them: the old ones that still hold, and the new")]));
        }
        all
    }

    async fn say(&self, args: &Value) -> Result<String, String> {
        let told: Told = converse(&ModMessage::Say { session_id: self.session.clone(), text: arg(args, "text") }).await
            .ok_or("Mouse Alerts didn't answer, so it wasn't posted.")?;
        told.error.map_or(Ok(told.text), Err)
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
        let [name, icon, job, why, know] = ["name", "icon", "job", "why", "know"].map(|k| arg(args, k));
        if name.is_empty() || job.is_empty() {
            return Err("It needs a name and a job.".into());
        }
        let card = HireCard { name, icon, job, why, program: self.kind.clone() };
        let this = self.clone();
        let mut choice = tokio::spawn(async move { this.hire(card, know).await });
        if let Ok(done) = tokio::time::timeout(PATIENCE, &mut choice).await {
            return done.unwrap_or_else(|e| Err(e.to_string()));
        }
        let session_id = self.session.clone();
        tokio::spawn(async move {
            if let Ok(Ok(text) | Err(text)) = choice.await {
                let _: Option<Told> = converse(&ModMessage::Tell { session_id, text: format!("About the agent you suggested: {text}") }).await;
            }
        });
        Ok("The card is still open, so the user is thinking about it. Their choice comes as a message. Don't start on that work; end your turn now, without asking about it again.".into())
    }

    /// Have the user choose, and hire it if that is what they want. Returns what to tell the agent.
    async fn hire(&self, card: HireCard, know: String) -> Result<String, String> {
        const STAY: &str = "Go on with it in this chat, with sub-agents if they help. Don't offer an agent for this again unless the user asks.";
        let request = question(&card, &self.session, &self.folder);
        let answers = loop {
            match converse::<Response>(&request).await {
                Some(Response { decision: Decision::Allow, answers }) if !answers.is_empty() => break answers,
                _ => tokio::time::sleep(ASK_AGAIN).await, // the app was restarted
            }
        };
        let chosen = match chosen(card, answers) {
            Ok(chosen) => chosen,
            Err(words) if words == KEEP => return Ok(format!("The user keeps it here. {STAY}")),
            Err(words) => return Ok(format!("Nobody was hired yet. The user says: {words}")),
        };
        let HireCard { name, icon, job, program, .. } = chosen;
        let hire = ModMessage::Hire { session_id: self.session.clone(), folder: self.folder.to_string_lossy().into(), name, icon, job: job.clone(), know, program };
        let told: Told = converse(&hire).await.ok_or("Mouse Alerts didn't answer, so nobody was hired.")?;
        match told.error {
            Some(error) => Err(format!("Not hired: {error}")),
            None => Ok(format!("Hired. {} Its job: {job}\nIt says hello to the user by itself and knows what you passed on. That work is its own now: \
                leave it alone here, and tell it in the group chat when something you do touches it.", told.text)),
        }
    }
}

fn question(card: &HireCard, session: &str, folder: &Path) -> Request {
    let option = |label: String| QuestionOption { label, description: String::new() };
    Request {
        kind: RequestKind::Question, tool: "hire".into(), summary: "This could use its own agent".into(), session_id: session.into(), patient: true,
        project: folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), project_dir: folder.to_string_lossy().into_owned(),
        questions: vec![QuestionSpec {
            question: format!("Hire {} {}?\n{}\n{}", card.icon, card.name, card.job.lines().next().unwrap_or_default(), card.why),
            options: vec![option(format!("Hire {}", card.name)), option(KEEP.into())], ..Default::default()
        }],
        hire: Some(card.clone()), ..Default::default()
    }
}

/// Who to hire, with what the user changed on the card; else what they said instead.
fn chosen(card: HireCard, answers: Vec<String>) -> Result<HireCard, String> {
    let mut answers = answers.into_iter();
    let choice = answers.next().unwrap_or_default();
    if choice != "hire" && choice != format!("Hire {}", card.name) {
        return Err(choice);
    }
    let mut or = |old: String| answers.next().unwrap_or(old);
    Ok(HireCard { icon: or(card.icon), name: or(card.name), job: or(card.job), program: or(card.program), why: card.why })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> HireCard {
        HireCard { name: "Shop".into(), icon: "🛒".into(), job: "In charge of the shop\nand prices".into(), why: "It lasts.".into(), program: "antigravity".into() }
    }

    #[test]
    fn hires_whom_the_user_agreed_to() {
        let all = |a: &[&str]| chosen(card(), a.iter().map(|s| s.to_string()).collect());
        assert_eq!(all(&["Hire Shop"]).unwrap(), card()); // from the box at the mouse
        let changed = all(&["hire", "🧪", "Store", "Sells", "omp"]).unwrap();
        assert_eq!((changed.icon.as_str(), changed.name.as_str(), changed.job.as_str(), changed.program.as_str()), ("🧪", "Store", "Sells", "omp"));
        assert_eq!(all(&[KEEP]).unwrap_err(), KEEP);
        assert_eq!(all(&["call it Store"]).unwrap_err(), "call it Store");
    }

    #[tokio::test]
    async fn has_notes_only_for_an_agent_that_stays() {
        let mut tools = Tools { session: "s".into(), folder: "C:\\Game".into(), kind: "antigravity".into(), notes: None };
        assert_eq!(tools.list().len(), 2);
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
