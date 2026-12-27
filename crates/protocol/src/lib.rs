use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub mod change;
pub mod form;
pub mod permission;

pub const PIPE_NAME: &str = r"\\.\pipe\mouse-alerts";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    #[default]
    Approval,
    Question,
    /// A fire-and-forget alert that Claude has finished a turn and is waiting for the user
    /// (driven by the Stop hook). Shown as an alert box with no decision to pipe back.
    Notification,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub kind: RequestKind,
    pub project: String,
    pub project_dir: String,
    pub tool: String,
    pub summary: String,
    pub detail: String,
    /// Claude's last assistant message (populated by the Stop hook; empty otherwise).
    /// `#[serde(default)]` so frames written before this field still deserialize.
    #[serde(default)]
    pub last_message: String,
    /// True when the Stop payload's `background_tasks` array was non-empty (Claude ended its
    /// turn with background work pending). `#[serde(default)]` so older frames parse as false,
    /// and non-Stop requests (which never set it) stay false.
    #[serde(default)]
    pub has_background_tasks: bool,
    /// What a Question asks. The answers come back in [`Response::answers`], in the same order.
    #[serde(default)]
    pub questions: Vec<QuestionSpec>,
    /// The agent session this came from (empty when the sender doesn't say).
    #[serde(default)]
    pub session_id: String,
    /// Set when a sub-agent raised this rather than the agent the user is talking to.
    #[serde(default)]
    pub agent_id: String,
    /// What that sub-agent is called, for the user.
    #[serde(default)]
    pub helper: String,
    /// True when the session runs one of our add-ons, so a reply typed in the box can reach it.
    #[serde(default)]
    pub can_reply: bool,
    /// True when that add-on also passes on pictures.
    #[serde(default)]
    pub can_attach: bool,
    /// Text in the title of the terminal this session runs in, when the agent sets one. It tells us
    /// whether the user is already looking at the session.
    #[serde(default)]
    pub window_title: String,
    /// The agent has no terminal to ask in instead, so this waits for as long as it takes.
    #[serde(default)]
    pub patient: bool,
    /// For a hook: which agent program this is, and the processes above it, as `foreground::hook_started_by` has them.
    #[serde(default)]
    pub program: String,
    #[serde(default)]
    pub started_by: Vec<u32>,
    /// An approval that can also cover the rest of the session: what that would allow.
    #[serde(default)]
    pub for_session: String,
    /// An approval whose no can come with the user's reason, in [`Response::answers`].
    #[serde(default)]
    pub takes_reason: bool,
    /// An approval that changes files: how, with `+`, `-` or a space in front of each line.
    #[serde(default)]
    pub diff: String,
    /// `detail` is a plan the user has to agree to, in Markdown.
    #[serde(default)]
    pub plan: bool,
    /// The step of the agent this is about, by its own id.
    #[serde(default)]
    pub step: String,
    /// What the button for a yes says, if not "Approve".
    #[serde(default)]
    pub yes: String,
    /// A question that the user may also turn down as a whole: that is a [`Decision::Deny`].
    #[serde(default)]
    pub can_refuse: bool,
    /// A question that offers to hire a lasting agent: who, to change before the user says yes.
    #[serde(default)]
    pub hire: Option<HireCard>,
    /// A question that offers to start on something in a chat of its own, to change the same way.
    #[serde(default)]
    pub start: Option<StartCard>,
}

/// What our add-on inside an agent tells the daemon. See `claude-mod/` and `omp-extension/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mod", rename_all = "snake_case")]
pub enum ModMessage {
    /// The session went idle: hold the line until its alert is answered. Gets a [`ReplyAnswer`].
    AwaitReply { session_id: String },
    /// The session takes whatever the user writes to it, at any time: hold the line until they do. Gets
    /// a [`ReplyAnswer`].
    /// `warms`: it can keep the AI's cache of the chat warm, when asked over this line.
    Listen { session_id: String, #[serde(default)] warms: bool },
    /// The session was given a prompt or an answer, so an alert saying it is waiting, or its
    /// question, is out of date.
    Prompted { session_id: String },
    /// It did, or tried to: how much of the chat came from the cache, and how much had to be read anew.
    Warmed { session_id: String, read: u64, written: u64, #[serde(default)] error: Option<String> },
    /// What the agent expects the user to say next.
    Guessed { session_id: String, text: String },
    /// What the session is doing, for the dock.
    Status(AgentStatus),
    /// The agent for the whole PC has something to say to another session, and the user agreed. Gets a [`Told`].
    Tell { session_id: String, text: String },
    /// The agent for the whole PC opens a chat for the user: `program` in `folder` as `role`, or going on with
    /// `session`. Gets a [`Told`] with its session, if it is known yet.
    /// With a `task` it begins on that at once; `is_new`: a project that has no folder yet.
    OpenChat {
        folder: String, #[serde(flatten)] runs: Runs, #[serde(default)] role: String, #[serde(default)] session: String,
        #[serde(default)] task: String, #[serde(default)] is_new: bool,
    },
    /// The user agreed to hire a lasting agent in `folder`; `know` is what it should be told. Gets a [`Told`].
    /// From an older add-on, which could only suggest one.
    Hire { session_id: String, folder: String, name: String, icon: String, job: String, #[serde(default)] know: String, #[serde(default)] program: String },
    /// The same for one or more at once.
    HireTeam { session_id: String, folder: String, agents: Vec<Newcomer> },
    /// The user agreed to a chat of its own for one job in `folder`, which the agent of `session_id` keeps track of. Gets a [`Told`].
    StartChat { session_id: String, folder: String, title: String, task: String, #[serde(flatten)] runs: Runs },
    /// The user agreed that the lasting agent called `to` leads the project of `session_id` from now on. Gets a [`Told`].
    PassLead { session_id: String, to: String },
    /// Add to the list of what the user asked for in its project, or change it; with none, only read it. Gets a [`Told`] with all of it.
    Asked { session_id: String, items: Vec<AskedItem> },
    /// The agent writes to those named in `to`, with commas, or with `@` in the text from an add-on of before 0.4.5. `later`: it can
    /// wait until they work anyway. Gets a [`Told`].
    Say { session_id: String, #[serde(default)] to: String, text: String, #[serde(default)] later: bool },
    /// The agent, in process `pid`, is about to change these files, given from the project's folder. Gets a [`Told`], with
    /// an `error` if it shouldn't yet.
    Change { session_id: String, pid: u32, files: Vec<String> },
    /// The agent is about to run a command. Gets a [`Turn`], at most `wait_secs` later.
    Job(JobAsk),
    /// That command came back.
    JobDone { id: u64 },
    /// Hold the line until it is this job's turn. Gets a [`Turn`].
    AwaitTurn { id: u64 },
    /// The lead of a project puts its waiting jobs in this order; with none, it only asks for them. `pids`: the processes
    /// above the sender, to know which agent it is. Gets a [`Told`].
    Order { pids: Vec<u32>, ids: Vec<u64> },
    /// What agents should know about sharing the PC. Gets a [`Told`] with it in `text`.
    Rules,
}

/// What a chat runs in. Empty: as the chat that starts it, if that runs in the same program. [`Runs::USUAL`]: what the user set for the program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runs {
    /// `omp`, or one of `kinds::KINDS` in the app.
    pub program: String,
    /// As the user would call it, like `opus`, or `provider/id`.
    pub model: String,
    /// How hard it thinks: `low`, `high`…
    pub level: String,
}

impl Runs {
    pub const USUAL: &'static str = "default";
    pub fn of(program: impl Into<String>) -> Self {
        Self { program: program.into(), ..Self::default() }
    }
}

/// A lasting agent to hire.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Newcomer {
    pub name: String,
    /// An emoji.
    pub icon: String,
    pub job: String,
    /// What the agent that suggested it passes on.
    pub know: String,
    #[serde(flatten)]
    pub runs: Runs,
    /// It leads the project.
    pub leads: bool,
}

/// One entry for the list of what the user asked for: a new one without an `id`, else what changes in that one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskedItem {
    pub id: u32,
    pub text: Option<String>,
    pub who: Option<String>,
    pub state: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobAsk {
    pub session_id: String,
    pub project: String,
    /// The agent's process.
    pub pid: u32,
    pub command: String,
    pub wait_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// Run it. When not, `say` is why, and what to do instead.
    pub go: bool,
    /// 0 for a command that nobody keeps track of.
    pub id: u64,
    /// For the agent to read; may be empty.
    pub say: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    /// Why it didn't get there.
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatus {
    pub session_id: String,
    pub state: AgentState,
    /// When it was sent, in ms since 1970. A later one can arrive first.
    pub at: u64,
    pub project: String,
    /// Its folder, as two projects can have the same name. Empty from an older add-on.
    #[serde(default)]
    pub project_dir: String,
    /// What the session is called; may be empty.
    #[serde(default)]
    pub title: String,
    /// The agent's process, to notice when it is gone; 0 if unknown.
    #[serde(default)]
    pub pid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    /// It can't go on without the user: an approval or a question.
    Waiting,
    Idle,
    /// The session ended.
    Gone,
}

/// The answer to [`ModMessage::AwaitReply`] and [`ModMessage::Listen`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyAnswer {
    /// What the user typed; `None` when the alert ended without a reply (or there wasn't one).
    pub reply: Option<String>,
    /// Files on this PC: the pictures they attached.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// The alert is still open but this wait has run its length: ask again.
    pub again: bool,
    /// The user wants this session closed.
    #[serde(default)]
    pub end: bool,
    /// Nothing to say: use the AI's cache of this chat once, so that it lasts longer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warm: bool,
}

/// Anything a client may send as its one frame.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Incoming {
    Mod(ModMessage),
    Alert(Request),
}

/// One selectable answer, shown as a card in the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

/// A lasting agent that another one suggests, or a `team` of them, each with its own name, icon, job and program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HireCard {
    pub name: String,
    /// An emoji.
    pub icon: String,
    pub job: String,
    pub why: String,
    #[serde(flatten)]
    pub runs: Runs,
    pub leads: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team: Vec<HireCard>,
}

/// A chat that an agent wants to start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartCard {
    pub folder: String,
    /// That folder is made first.
    pub is_new: bool,
    /// What the agent there hears first.
    pub task: String,
    #[serde(flatten)]
    pub runs: Runs,
}

/// One question; an agent can ask several at once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionSpec {
    pub question: String,
    /// Empty when the answer is typed.
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// True when the user may pick more than one option.
    #[serde(default)]
    pub multi_select: bool,
    /// Options (by index) the agent picked in advance.
    #[serde(default)]
    pub selected: Vec<usize>,
    /// Text the agent filled in in advance.
    #[serde(default)]
    pub value: String,
    /// Pictures that go with it: files on this PC, or `data:` URLs.
    #[serde(default)]
    pub pictures: Vec<String>,
    /// The answer is a password or the like, so it isn't shown while it is typed.
    #[serde(default)]
    pub secret: bool,
    /// Only the options will do, not the user's own words.
    #[serde(default)]
    pub closed: bool,
    /// It can't stay empty, though it is one of several.
    #[serde(default)]
    pub required: bool,
    /// One of a stack to swipe through: the first option is yes, the second no, and it may be skipped.
    #[serde(default)]
    pub card: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Deny,
    Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub decision: Decision,
    /// The user's answer to each of the request's questions; empty when they didn't answer here.
    /// For an approval: [`SESSION`] with a yes for the rest of the session, or why not with a no.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
}

/// In the answers of a yes: it goes for the rest of the session.
pub const SESSION: &str = "session";

impl Response {
    pub fn is_for_session(&self) -> bool {
        self.decision == Decision::Allow && self.answers.first().is_some_and(|a| a == SESSION)
    }

    /// Why the user said no, if they wrote that.
    pub fn reason(&self) -> Option<&str> {
        self.answers.first().map(|a| a.trim()).filter(|a| self.decision == Decision::Deny && !a.is_empty())
    }
}

/// How Claude Code and Codex hear of that.
pub fn said_no(reason: &str) -> String {
    format!("The user said no, and wrote: {reason}")
}

impl From<Decision> for Response {
    fn from(decision: Decision) -> Self {
        Self { decision, answers: Vec::new() }
    }
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(msg).map_err(io::Error::other)?;
    let len = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> io::Result<T> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn what_a_chat_runs_in_may_be_left_out() {
        let of = |rest: &str| match serde_json::from_str(&format!(r#"{{"mod":"start_chat","session_id":"s","folder":"C:\\Game","title":"T","task":"t"{rest}}}"#)).unwrap() {
            ModMessage::StartChat { runs, .. } => runs,
            other => panic!("{other:?}"),
        };
        assert_eq!(of(""), Runs::default());
        assert_eq!(of(r#","program":"omp""#), Runs::of("omp")); // an older add-on
        assert_eq!(of(r#","program":"omp","model":"a/b","level":"high""#), Runs { program: "omp".into(), model: "a/b".into(), level: "high".into() });
    }

    #[test]
    fn request_round_trips_through_a_frame() {
        let req = Request {
            kind: RequestKind::Approval,
            project: "Mouse Alerts".into(),
            project_dir: r"C:\Users\me\Git Repos\Mouse Alerts".into(),
            tool: "Bash".into(),
            summary: "Run the test suite".into(),
            detail: "npm test".into(),
            ..Default::default()
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &req).unwrap();
        let mut cursor = Cursor::new(buf);
        let back: Request = read_frame(&mut cursor).unwrap();
        assert_eq!(req, back);
    }

    #[test]
    fn request_defaults_last_message_when_absent() {
        // A frame written without `last_message` (older hook) still parses.
        let json = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert_eq!(back.last_message, "");
    }

    #[test]
    fn request_round_trips_last_message() {
        let mut req = Request {
            kind: RequestKind::Notification, project: "p".into(), project_dir: "d".into(),
            tool: String::new(), summary: "s".into(), detail: String::new(),
            last_message: "Pick option 1. Subagent-Driven".into(),
            ..Default::default()
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &req).unwrap();
        let back: Request = read_frame(&mut Cursor::new(buf)).unwrap();
        req.last_message = "Pick option 1. Subagent-Driven".into();
        assert_eq!(back, req);
    }

    #[test]
    fn response_round_trips() {
        let resp = Response { decision: Decision::Allow, answers: vec!["SQLite".into()] };
        let mut buf = Vec::new();
        write_frame(&mut buf, &resp).unwrap();
        let back: Response = read_frame(&mut Cursor::new(buf)).unwrap();
        assert_eq!(resp, back);
    }

    #[test]
    fn request_defaults_has_background_tasks_when_absent() {
        let json = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert!(!back.has_background_tasks);
    }

    #[test]
    fn request_defaults_questions_when_absent() {
        let json = br#"{"kind":"question","project":"p","project_dir":"d","tool":"AskUserQuestion","summary":"q","detail":"A\nB"}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert!(back.questions.is_empty());
    }

    #[test]
    fn question_spec_round_trips() {
        let q = QuestionSpec {
            question: "Which DB?".into(),
            options: vec![QuestionOption { label: "PG".into(), description: "x".into() }],
            multi_select: true,
            ..Default::default()
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &q).unwrap();
        let back: QuestionSpec = read_frame(&mut Cursor::new(buf)).unwrap();
        assert_eq!(q, back);
    }

    #[test]
    fn mod_messages_and_alerts_share_the_pipe_unambiguously() {
        let wait = ModMessage::AwaitReply { session_id: "s".into() };
        let parsed: Incoming = serde_json::from_slice(&serde_json::to_vec(&wait).unwrap()).unwrap();
        assert_eq!(parsed, Incoming::Mod(wait));
        let status = br#"{"mod":"status","session_id":"s","state":"working","at":5,"project":"p","pid":7}"#;
        let Incoming::Mod(ModMessage::Status(s)) = serde_json::from_slice(status).unwrap() else { panic!("not a status") };
        assert_eq!((s.state, s.at, s.pid), (AgentState::Working, 5, 7));
        let old_hook = br#"{"kind":"notification","project":"p","project_dir":"d","tool":"","summary":"s","detail":""}"#;
        let Incoming::Alert(req) = serde_json::from_slice(old_hook).unwrap() else { panic!("not an alert") };
        assert!(!req.can_reply && req.agent_id.is_empty());
    }
}
