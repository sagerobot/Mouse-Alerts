//! The lasting agents: each has a name, a job in one project, and notes. A chat of theirs may end; the next one
//! begins with the job and the notes, so it is the same agent.
//!
//! They run without a terminal, in OMP or one of `kinds::KINDS`. One that has nothing to do is ended after a while, which its bubble doesn't
//! show: writing to it goes on with its chat.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::labels::key;

/// The session of one for the pages, when it has no chat to show, is this and its id.
const PREFIX: &str = "crew:";
/// Left alone for this long, its program ends.
const REST: Duration = Duration::from_secs(60 * 60);
const TICK: Duration = Duration::from_secs(60);
const NAME_CHARS: usize = 40;
const JOB_CHARS: usize = 60_000;
const NOTES_CHARS: usize = 8000;
const MOST_AT_ONCE: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// An emoji.
    pub icon: String,
    /// The project's folder.
    pub folder: String,
    pub job: String,
    /// What it began as: the id of a role, or empty.
    pub role: String,
    /// It leads its project. One at most does: `make_lead`.
    pub leads: bool,
    /// What its new chats run in: `omp` (or empty), or one of `kinds::KINDS`.
    pub program: String,
    /// Who created it, and the chat that was in. Empty: the user.
    pub by: String,
    pub by_session: String,
    /// In ms since 1970.
    pub made: u64,
    /// All of its chats, the newest last.
    pub chats: Vec<String>,
    /// The one it goes on with, unless the user ended it.
    pub chat: Option<String>,
    /// The user sent it to rest: it has no bubble.
    pub resting: bool,
    /// The user let it go.
    pub gone: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    members: Vec<Member>,
    /// The folders the user keeps on the list of projects.
    projects: Vec<String>,
}

#[derive(Default)]
pub struct Crew(Mutex<Option<Saved>>);

/// What a new one needs: from the page of its project, or from another agent.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Hire {
    pub folder: String,
    pub name: String,
    pub icon: String,
    pub job: String,
    /// `lead` is the same as `leads`.
    pub role: String,
    pub leads: bool,
    /// Empty: what the chat runs in that hires it, or becomes it.
    pub program: String,
    /// What the agent that hires it passes on.
    pub know: String,
    pub by_session: String,
    /// A chat that becomes this agent, instead of a new one.
    pub session: Option<String>,
}

impl Member {
    /// As the pages know it.
    pub fn session(&self) -> String {
        self.chat.clone().unwrap_or_else(|| format!("{PREFIX}{}", self.id))
    }

    fn called(&self) -> String {
        format!("{} {}", self.icon, self.name).trim().into()
    }

    pub fn project(&self) -> String {
        crate::labels::of(Path::new(&self.folder))
    }

    fn is(&self, session: &str) -> bool {
        self.chats.iter().any(|c| c == session) || session.strip_prefix(PREFIX) == Some(&self.id)
    }
}

pub fn root(folder: &str) -> String {
    crate::icons::root(Path::new(folder)).to_string_lossy().replace('/', "\\").trim_end_matches('\\').into()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---- keeping them ----

fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mouse-alerts"))
}

fn load(file: &Path) -> Saved {
    let Ok(bytes) = std::fs::read(file) else { return Saved::default() };
    let mut saved = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = std::fs::copy(file, file.with_extension("broken")); // saving would wipe it
        Saved::default()
    });
    // To lead was a role until 0.4.3, which one had for good.
    let leads: Vec<String> = saved.members.iter_mut().filter(|m| m.role == "lead").filter_map(|m| {
        m.role.clear();
        (!m.gone).then(|| m.id.clone())
    }).collect();
    for id in leads.iter().rev() {
        make_lead(&mut saved, id); // the first of a project is the last one here, and stays it
    }
    saved
}

/// Have `id` lead its project. Returns who did before, if it was another one.
fn make_lead(saved: &mut Saved, id: &str) -> Option<String> {
    let folder = key(&saved.members.iter().find(|m| m.id == id)?.folder);
    let mut before = None;
    for m in saved.members.iter_mut().filter(|m| key(&m.folder) == folder) {
        if m.leads && m.id != id {
            before = Some(m.id.clone());
        }
        m.leads = m.id == id;
    }
    before
}

fn file() -> Option<PathBuf> {
    Some(dir()?.join("crew.json"))
}

/// Only look.
fn see<T>(app: &AppHandle, look: impl FnOnce(&Saved) -> T) -> T {
    look(app.state::<Crew>().0.lock().unwrap().get_or_insert_with(|| file().as_deref().map(load).unwrap_or_default()))
}

/// Change something, and keep it.
fn with<T>(app: &AppHandle, act: impl FnOnce(&mut Saved) -> T) -> T {
    let state = app.state::<Crew>();
    let mut saved = state.0.lock().unwrap();
    let saved = saved.get_or_insert_with(|| file().as_deref().map(load).unwrap_or_default());
    let before = saved.clone();
    let done = act(saved);
    if *saved != before {
        if let Some((file, json)) = file().zip(serde_json::to_vec_pretty(saved).ok()) {
            if let Err(e) = crate::store::replace(&file, json) {
                crate::boxlog::log(&format!("crew: not saved: {e}"));
            }
        }
    }
    done
}

/// Change the one with this `id`.
fn change<T>(app: &AppHandle, id: &str, act: impl FnOnce(&mut Member) -> T) -> Result<T, String> {
    with(app, |s| s.members.iter_mut().find(|m| m.id == id).map(act)).ok_or_else(|| "That agent is gone.".into())
}

/// Whose chat `session` is.
pub fn of(app: &AppHandle, session: &str) -> Option<Member> {
    see(app, |s| s.members.iter().find(|m| !m.gone && m.is(session)).cloned())
}

/// Those of the project called `name`.
pub fn in_project(app: &AppHandle, name: &str) -> Vec<Member> {
    see(app, |s| s.members.iter().filter(|m| !m.gone && m.project() == name).cloned().collect())
}

fn notes_file(id: &str) -> Option<PathBuf> {
    Some(dir()?.join("crew").join(format!("{id}.md")))
}

/// Where its notes are, for our extension in OMP.
pub fn notes_for(app: &AppHandle, session: &str) -> Option<(&'static str, PathBuf)> {
    of(app, session).and_then(|m| notes_file(&m.id)).map(|f| ("MOUSE_ALERTS_NOTES", f))
}

fn write_notes(id: &str, text: &str) -> Result<PathBuf, String> {
    let file = notes_file(id).ok_or("no settings folder")?;
    std::fs::create_dir_all(file.parent().unwrap_or(&file)).map_err(|e| e.to_string())?;
    if !file.exists() || !text.is_empty() {
        crate::store::replace(&file, text).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

// ---- their bubbles ----

/// Add who is who to `agents`, as the dock has them, and a bubble for each that has none and doesn't rest.
pub fn add_to(app: &AppHandle, agents: &mut Vec<Value>) {
    let members = see(app, |s| s.members.clone());
    for m in members.iter().filter(|m| !m.gone) {
        let who = json!({ "id": m.id, "name": m.name, "icon": m.icon, "job": m.job.lines().next().unwrap_or_default(), "leads": m.leads });
        let mut runs = false;
        for agent in agents.iter_mut().filter(|a| a["session"].as_str().is_some_and(|s| m.is(s))) {
            agent["crew"] = who.clone();
            agent["name"] = json!(m.called());
            runs = true;
        }
        if !runs && !m.resting {
            agents.push(json!({
                "session": m.session(), "project": m.project(), "title": "", "name": m.called(), "crew": who, "doing": "done", "since": 0,
                "seen": true, "unread": app.state::<crate::news::News>().count(&m.session()), "background": true,
                "resting": m.chat.is_none(), "asleep": m.chat.is_some(),
            }));
        }
    }
}

// ---- their chats ----

/// What it is told in each new chat. `asked`: what is open on the list of what the user asked for.
fn brief(m: &Member, all: &[Member], notes: &str, file: &Path, asked: Option<&str>) -> String {
    let others: Vec<String> = all.iter().filter(|o| o.id != m.id && !o.gone && key(&o.folder) == key(&m.folder)).map(|o| {
        let by = if o.is(&m.by_session) { " (It created you.)" } else if m.is(&o.by_session) { " (You created it.)" } else { "" };
        format!("- {}{}: {}{by}", o.name, if o.leads { " (leads)" } else { "" }, o.job.lines().next().unwrap_or_default())
    }).collect();
    let creator = if m.by.is_empty() || all.iter().any(|o| o.is(&m.by_session)) { String::new() } else { format!("{} created you, in a chat with the user.\n", m.by) };
    let others = if others.is_empty() { "Nobody else yet.".into() } else { others.join("\n") };
    let mut role = crate::roles::brief_for(&m.role).map(|b| format!("\n# How you work\n{b}\n")).unwrap_or_default();
    if m.leads {
        role += &format!("\n{}\n", crate::roles::LEAD);
        if let Some(asked) = asked {
            role += &format!("\n## What the user asked for, and is still open\n{asked}\n");
        }
    }
    let notes: String = notes.trim().chars().take(NOTES_CHARS).collect();
    include_str!("../roles/crew.md")
        .replace("{name}", &m.name).replace("{project}", &m.project()).replace("{others}", &(creator + &others))
        .replace("{notes}", &file.to_string_lossy()).replace("{job}", m.job.trim())
        + "\n### What they say now\n" + if notes.is_empty() { "Nothing yet." } else { &notes } + "\n" + &role
}

fn prepare(app: &AppHandle, m: &Member, session: &str) -> Result<(), String> {
    let notes = write_notes(&m.id, "")?;
    let known = std::fs::read_to_string(&notes).unwrap_or_default();
    let all = see(app, |s| s.members.clone());
    let asked = crate::asked::open_ones(app, &m.project());
    let file = crate::roles::write_brief(session, &brief(m, &all, &known, &notes, asked.as_deref()))?;
    std::fs::write(file.with_extension("role"), json!([m.role, m.name]).to_string()).map_err(|e| e.to_string()) // for the group chat
}

/// `session` is what it goes on with from now on. The one before ends, once it is done and read.
fn goes_on_with(m: &mut Member, session: &str) {
    m.chats.retain(|c| c != session);
    m.chats.push(session.into());
    m.chat = Some(session.into());
    m.resting = false;
}

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn start(app: &AppHandle, id: &str, opener: Option<&str>) -> Result<String, String> {
    let session = uuid::Uuid::new_v4().to_string();
    // Before it runs, or it would show up as somebody else.
    let before = change(app, id, |m| {
        let before = m.clone();
        goes_on_with(m, &session);
        before
    })?;
    let started = match prepare(app, &before, &session) {
        Ok(()) => crate::omp::start_new(app, &before.folder, session, opener, &before.program).await,
        Err(e) => Err(e),
    };
    if started.is_err() {
        let _ = change(app, id, |m| *m = before);
    }
    crate::dock::changed(app);
    started
}

/// Start a new chat with the one that `session` is of. Returns its session.
#[tauri::command]
pub async fn crew_start(app: AppHandle, session: String) -> Result<String, String> {
    crate::noting::settled(&app, &session).await;
    let _turn = ONE_AT_A_TIME.lock().await;
    let m = of(&app, &session).ok_or("That agent is gone.")?;
    start(&app, &m.id, None).await
}

/// The session to write to when the user, or another agent, writes to `session`: one that sleeps wakes up in the chat it
/// was in, or in a new one if that was ended.
pub async fn awake(app: &AppHandle, session: String) -> Result<String, String> {
    if crate::dock::is_listed(app, &session) || of(app, &session).is_none() {
        return Ok(session);
    }
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some(m) = of(app, &session) else { return Ok(session) }; // as it is by now
    let Some(chat) = m.chat.clone() else { return start(app, &m.id, None).await };
    if crate::dock::is_listed(app, &chat) {
        return Ok(chat);
    }
    let folder = crate::chat::read(app, chat.clone(), |t, _| t.cwd().to_string()).await.ok().filter(|f| Path::new(f).is_dir()).unwrap_or(m.folder);
    crate::omp::omp_start(app.clone(), folder, Some(chat)).await
}

/// `session` runs now.
pub fn is_now(app: &AppHandle, session: &str) {
    if let Some(m) = of(app, session) {
        let _ = change(app, &m.id, |m| goes_on_with(m, session));
    }
}

/// Whether `session` is the chat of one that isn't running, and would wake up when written to.
pub fn sleeps(app: &AppHandle, session: &str) -> bool {
    !crate::dock::is_listed(app, session) && of(app, session).is_some_and(|m| m.chat.as_deref() == Some(session))
}

/// The user ended `session`: the next message begins a new chat.
pub fn ended(app: &AppHandle, session: &str) {
    if let Some(m) = of(app, session).filter(|m| m.chat.as_deref() == Some(session)) {
        let _ = change(app, &m.id, |m| m.chat = None);
        crate::dock::changed(app);
    }
}

pub async fn run(app: AppHandle) {
    loop {
        tokio::time::sleep(TICK).await;
        for session in crate::dock::listed(&app) {
            // One the user left for a new chat only had to finish, and to be read. One that was there for a job ends once that is done.
            let rest = match of(&app, &session) {
                Some(m) if m.chat.as_ref() == Some(&session) => REST,
                Some(_) => Duration::ZERO,
                None if crate::asked::is_done(&app, &session) => REST,
                None => continue,
            };
            if !crate::omp::has(&app, &session) || crate::chat::is_showing(&app, &session) || crate::warm::is_kept(&app, &session) {
                continue;
            }
            if crate::dock::rests(&app, &session).is_some_and(|since| now().saturating_sub(since) > rest.as_millis() as u64) {
                let _ = crate::omp::end(&app, &session).await;
            }
        }
    }
}

// ---- hiring them, and what the user does with them ----

fn clean(name: &str, icon: &str, job: &str) -> Result<(String, String, String), String> {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_CHARS).collect();
    let job = job.trim();
    if name.is_empty() || job.is_empty() {
        return Err("It needs a name and a job.".into());
    }
    if job.chars().count() > JOB_CHARS {
        return Err("That job is too long.".into());
    }
    let icon = icon.trim().chars().take(12).collect::<String>();
    Ok((name, if icon.is_empty() { "🤖".into() } else { icon }, job.into()))
}

/// A program that can run without a terminal.
fn runs_in(program: &str) -> Result<String, String> {
    if program == "omp" || crate::kinds::kind(program).is_some() { Ok(program.into()) } else { Err("A lasting agent can't run in that program.".into()) }
}

/// Who `ask` is about, if that can be. `with`: those that are hired together with it.
fn newcomer(app: &AppHandle, ask: &Hire, with: &[Member]) -> Result<Member, String> {
    let (name, icon, job) = clean(&ask.name, &ask.icon, &ask.job)?;
    if !Path::new(&ask.folder).is_dir() {
        return Err(format!("The folder is gone: {}", ask.folder));
    }
    let folder = root(&ask.folder);
    if crate::pc::is_its(&folder) {
        return Err("Choose the folder of a project.".into());
    }
    let is_taken = see(app, |s| s.members.iter().chain(with).any(|m| !m.gone && key(&m.folder) == key(&folder) && m.name.to_lowercase() == name.to_lowercase()));
    if is_taken {
        return Err(if with.iter().any(|m| m.name.to_lowercase() == name.to_lowercase()) { format!("Two of them are called {name}.") }
            else { format!("There is a {name} in this project already.") });
    }
    if ask.session.as_deref().is_some_and(|s| of(app, s).is_some()) {
        return Err("That chat has an agent already.".into());
    }
    let by = match &ask.by_session {
        by if by.is_empty() => String::new(),
        by => match of(app, by) {
            Some(m) => m.name,
            None => crate::roles::role_of(by).map_or_else(|| "Another agent".into(), |(_, name)| name),
        },
    };
    let program = match (ask.program.as_str(), ask.session.as_deref().unwrap_or(&ask.by_session)) {
        ("", "") => "omp".into(),
        ("", other) => crate::omp::program_of(app, other).into(),
        (chosen, _) => runs_in(chosen)?,
    };
    let leads = ask.leads || ask.role == "lead";
    let role = if ask.role == "lead" { String::new() } else { ask.role.clone() };
    Ok(Member { program, id: uuid::Uuid::new_v4().to_string(), name, icon, folder, job, role, leads, by, by_session: ask.by_session.clone(), made: now(), ..Default::default() })
}

/// Hire all of `asks`, for one project. The one that leads, or the first, says hello; the others start when someone writes to them.
pub async fn hire(app: &AppHandle, asks: Vec<Hire>) -> Result<Vec<Member>, String> {
    if asks.is_empty() || asks.len() > MOST_AT_ONCE {
        return Err(format!("Hire one to {MOST_AT_ONCE} agents at once."));
    }
    let mut new: Vec<Member> = Vec::new();
    for ask in &asks {
        let mut m = newcomer(app, ask, &new)?;
        m.leads &= !new.iter().any(|o| o.leads);
        new.push(m);
    }
    for (m, ask) in new.iter_mut().zip(&asks) {
        if !ask.know.trim().is_empty() {
            let from = if m.by.is_empty() { "the user" } else { &m.by };
            write_notes(&m.id, &format!("What {from} passed on when you began:\n{}\n", ask.know.trim()))?;
        }
        if let Some(session) = &ask.session {
            goes_on_with(m, session);
        }
    }
    let first = new.iter().position(|m| m.leads).unwrap_or(0);
    let (id, project, leads) = (new[first].id.clone(), new[first].project(), new[first].leads);
    let led = leads.then(|| crate::room::chosen_lead(app, &project)).flatten();
    let before = with(app, |s| {
        s.members.extend(new.iter().cloned());
        if !s.projects.iter().any(|p| key(p) == key(&new[0].folder)) {
            s.projects.push(new[0].folder.clone());
        }
        leads.then(|| make_lead(s, &id)).flatten()
    });
    let done = match &asks[first].session {
        Some(session) => take_over(app, &new[first], session).await.map(|()| session.clone()),
        None => {
            let _turn = ONE_AT_A_TIME.lock().await;
            let team = if new.len() > 1 {
                " The others who were hired with you have not started yet: each wakes up when you name it in the group chat. Give them nothing to do before the user has answered."
            } else { "" };
            start(app, &id, Some(&format!("{}{team}", crate::roles::OPENER))).await
        }
    };
    let session = match done {
        Ok(session) => session,
        Err(e) => {
            with(app, |s| {
                s.members.retain(|o| !new.iter().any(|m| m.id == o.id));
                if let Some(before) = &before {
                    make_lead(s, before);
                }
            });
            crate::dock::changed(app);
            return Err(e);
        }
    };
    if new.len() > 1 {
        let names: Vec<String> = new.iter().map(|m| format!("{} @{}", m.icon, crate::room::as_name(&m.name))).collect();
        crate::room::note(app, &project, &format!("New here: {}. Write to all of them, or name one with @.", names.join(", ")));
    }
    if leads {
        if let Some(before) = before.and_then(|id| of(app, &format!("{PREFIX}{id}"))) {
            brief_again(app, &before);
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move { crate::room::lead_passed(&app, &project, led, &session, (false, true)).await });
    }
    crate::dock::changed(app);
    Ok(see(app, |s| new.iter().filter_map(|m| s.members.iter().find(|o| o.id == m.id).cloned()).collect()))
}

/// What the agent that hired them is told.
pub fn who_came(all: &[Member]) -> String {
    let names: Vec<String> = all.iter().map(|m| format!("{} (@{} in the group chat{})", m.name, crate::room::as_name(&m.name), if m.leads { ", leads" } else { "" })).collect();
    let then = if all.len() > 1 { " The first to speak is the one that leads, or the first of them; the others wake up when someone writes to them." } else { "" };
    format!("Here now, each with a bubble of its own: {}.{then}", names.join(", "))
}

/// The brief of its chat says who leads. It is read again when that wakes up.
fn brief_again(app: &AppHandle, m: &Member) {
    if let Some(chat) = &m.chat {
        let _ = prepare(app, m, chat);
    }
}

/// Have the agent with this `id` lead its project. `old_knows`: the one that did writes the handover by itself.
fn lead(app: &AppHandle, id: &str, old_knows: bool) -> Result<(), String> {
    let m = see(app, |s| s.members.iter().find(|m| m.id == id && !m.gone).cloned()).ok_or("That agent is gone.")?;
    if m.leads {
        return Err(format!("{} leads already.", m.name));
    }
    let project = m.project();
    let led = crate::room::chosen_lead(app, &project);
    let before = with(app, |s| {
        let before = make_lead(s, id);
        s.members.iter_mut().filter(|m| m.id == id).for_each(|m| m.resting = false);
        before
    });
    for id in before.iter().map(String::as_str).chain([id]) {
        if let Some(m) = of(app, &format!("{PREFIX}{id}")) {
            brief_again(app, &m);
        }
    }
    let (app, session) = (app.clone(), m.session());
    // One without a chat reads it when it gets one.
    let knows = m.chat.is_none();
    tauri::async_runtime::spawn(async move { crate::room::lead_passed(&app, &project, led, &session, (old_knows, knows)).await });
    Ok(())
}

#[tauri::command]
pub fn crew_lead(app: AppHandle, id: String) -> Result<(), String> {
    lead(&app, &id, false)
}

/// The agent of `session` asked the user to have the one called `to` lead, and they agreed. Returns what it has to do now.
pub fn pass_lead(app: &AppHandle, session: &str, to: &str) -> Result<String, String> {
    let project = project_of(app, session).ok_or("Mouse Alerts doesn't know your project.")?;
    let to = crate::room::as_name(to.trim_start_matches('@')).to_lowercase();
    let all = in_project(app, &project);
    let m = all.iter().find(|m| crate::room::as_name(&m.name).to_lowercase() == to)
        .ok_or_else(|| format!("No lasting agent here is called that. There are: {}.", all.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    let is_own = crate::room::chosen_lead(app, &project).is_some_and(|(lead, _)| lead == session);
    lead(app, &m.id, is_own)?;
    if m.is(session) {
        let guide = crate::roles::lead_guide()?;
        return Ok(format!("You lead now. How that works is in {}: read it. The one that led before writes you a handover.", guide.display()));
    }
    let name = crate::room::as_name(&m.name);
    Ok(if is_own {
        crate::room::handover(&name, &format!("Send it with the group_chat tool, beginning with @{name}. Then tell the user in a sentence that {} leads now.", m.name))
    } else { format!("{} leads now, and was told.", m.name) })
}

/// The project that `session` works in, also while it sleeps.
pub fn project_of(app: &AppHandle, session: &str) -> Option<String> {
    crate::dock::project_of(app, session).or_else(|| of(app, session).map(|m| m.project()))
}

/// The chat `session` becomes `m`. It knows nothing of that yet, and has to write its first notes.
async fn take_over(app: &AppHandle, m: &Member, session: &str) -> Result<(), String> {
    prepare(app, m, session)?;
    let brief = crate::roles::brief_of(session).ok_or("no settings folder")?;
    let notes = notes_file(&m.id).ok_or("no settings folder")?;
    let text = format!("From now on you are a lasting agent here: {}. Your job: {}\n\nRead {} now, which says how that works. \
        Then write your first notes into {}: what a new chat of yours needs to know from this one. Then tell me in a sentence or two what you noted.",
        m.name, m.job, brief.display(), notes.display());
    crate::chat::chat_write(app.clone(), session.into(), text, Vec::new()).await
}

#[tauri::command]
pub async fn crew_hire(app: AppHandle, asks: Vec<Hire>) -> Result<String, String> {
    let all = hire(&app, asks).await?;
    all.iter().find(|m| m.leads).or(all.first()).map(Member::session).ok_or_else(|| "That agent is gone.".into())
}

#[tauri::command]
pub fn crew_change(app: AppHandle, id: String, name: String, icon: String, job: String, program: String) -> Result<(), String> {
    let (name, icon, job) = clean(&name, &icon, &job)?;
    let program = runs_in(&program)?;
    let m = change(&app, &id, |m| {
        let is_renamed = m.name != name;
        (m.name, m.icon, m.job, m.program) = (name, icon, job, program);
        is_renamed.then(|| m.clone())
    })?;
    if let Some(m) = m {
        crate::room::forget_name(&app, &m.project(), &m.session());
    }
    crate::dock::changed(&app);
    Ok(())
}

/// The user gave the chat of one another name.
pub fn rename(app: &AppHandle, m: &Member, name: &str) -> Result<(), String> {
    let name = name.trim().strip_prefix(m.icon.as_str()).unwrap_or(name).trim();
    if name.is_empty() || name == m.name { return Ok(()) }
    crew_change(app.clone(), m.id.clone(), name.into(), m.icon.clone(), m.job.clone(), if m.program.is_empty() { "omp".into() } else { m.program.clone() })
}

#[tauri::command]
pub fn crew_icon(app: AppHandle, id: String, icon: String) -> Result<(), String> {
    let m = change(&app, &id, |m| m.clone())?;
    crew_change(app, id, m.name, icon, m.job, if m.program.is_empty() { "omp".into() } else { m.program })
}

/// Send one to rest, or back to work. Resting it has no bubble and no program; its chat stays.
#[tauri::command]
pub async fn crew_rest(app: AppHandle, id: String, rest: bool) -> Result<(), String> {
    let m = change(&app, &id, |m| m.clone())?;
    if rest {
        stop(&app, &m).await?;
    }
    change(&app, &id, |m| m.resting = rest)?;
    crate::dock::changed(&app);
    Ok(())
}

/// End what runs of it, but keep the chat to go on with.
async fn stop(app: &AppHandle, m: &Member) -> Result<(), String> {
    for session in m.chats.iter().filter(|c| crate::dock::is_listed(app, c)) {
        crate::dock::close(app, session).await?;
    }
    Ok(())
}

/// The user lets one go, or takes it back.
#[tauri::command]
pub async fn crew_let_go(app: AppHandle, id: String, gone: bool) -> Result<(), String> {
    let m = change(&app, &id, |m| m.clone())?;
    if gone {
        stop(&app, &m).await?;
    }
    change(&app, &id, |m| (m.gone, m.resting, m.leads) = (gone, !gone, false))?;
    crate::dock::changed(&app);
    Ok(())
}

/// Open its notes, to read or change.
#[tauri::command]
pub fn crew_notes(id: String) -> Result<(), String> {
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err("That agent is gone.".into());
    }
    open::that_detached(write_notes(&id, "")?).map_err(|e| e.to_string())
}

// ---- the projects ----

/// The folder the pages mean with `project:<folder>`.
pub fn folder_in(session: &str) -> Option<&str> {
    session.strip_prefix("project:")
}

fn shown(m: &Member) -> Value {
    let mut shown = json!(m);
    shown["session"] = json!(m.session());
    shown
}

/// The projects on the user's list: `Project` in `projects.ts`.
#[tauri::command]
pub fn projects(app: AppHandle) -> Vec<Value> {
    see(&app, |s| {
        s.projects.iter().map(|folder| json!({
            "folder": folder, "name": crate::labels::of(Path::new(folder)), "exists": Path::new(folder).is_dir(),
            "members": s.members.iter().filter(|m| !m.gone && key(&m.folder) == key(folder)).map(shown).collect::<Vec<_>>(),
        })).collect()
    })
}

/// The project that `folder` is in, whether it is on the list or not.
#[tauri::command]
pub fn project(app: AppHandle, folder: String) -> Value {
    let folder = root(&folder);
    let name = crate::labels::of(Path::new(&folder));
    let asked = crate::asked::shown(&app, &name);
    see(&app, |s| json!({
        "folder": folder, "name": name, "asked": asked, "exists": Path::new(&folder).is_dir(), "kept": s.projects.iter().any(|p| key(p) == key(&folder)),
        "members": s.members.iter().filter(|m| key(&m.folder) == key(&folder)).map(shown).collect::<Vec<_>>(),
    }))
}

/// Put a project on the list, or take it off.
#[tauri::command]
pub fn project_keep(app: AppHandle, folder: String, keep: bool) -> Result<(), String> {
    let folder = root(&folder);
    with(&app, |s| {
        if !keep && s.members.iter().any(|m| !m.gone && key(&m.folder) == key(&folder)) {
            return Err("It still has agents. Let them go first.".into());
        }
        s.projects.retain(|p| key(p) != key(&folder));
        if keep {
            s.projects.push(folder);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> Member {
        Member { id: id.into(), name: name.into(), icon: "🛒".into(), folder: "C:\\Git\\Game".into(), job: format!("{name} things\nand more"), chats: vec![format!("{id}1")], chat: Some(format!("{id}1")), ..Default::default() }
    }

    #[test]
    fn its_brief_says_who_everyone_is_and_what_it_noted() {
        let lead = member("a", "Lead");
        let shop = Member { by: "Lead".into(), by_session: "a1".into(), role: "planner".into(), ..member("b", "Shop") };
        let away = Member { gone: true, ..member("c", "Old") };
        let elsewhere = Member { folder: "C:\\Git\\Other".into(), ..member("d", "Stranger") };
        let all = [lead.clone(), shop.clone(), away, elsewhere];
        let text = brief(&shop, &all, "Prices are in `shop.json`.", Path::new("n.md"), Some("1. Bows"));
        assert!(text.contains("# You are Shop") && text.contains("- Lead: Lead things (It created you.)") && text.contains("Prices are in") && text.contains("You plan first"));
        assert!(!text.contains("Old") && !text.contains("Stranger") && !["{name}", "{job}", "{others}", "{notes}", "{project}"].iter().any(|gap| text.contains(gap)));
        assert!(!text.contains("# You are the lead") && !text.contains("1. Bows"));
        assert!(brief(&lead, &all, "", Path::new("n.md"), None).contains("- Shop: Shop things (You created it.)"));
        let leads = Member { leads: true, ..shop.clone() };
        let text = brief(&leads, &all, "", Path::new("n.md"), Some("1. Bows"));
        assert!(text.contains("# You are the lead") && text.contains("1. Bows"));
        assert!(brief(&lead, &[lead.clone(), leads], "", Path::new("n.md"), None).contains("- Shop (leads): Shop things"));
        // Hired in a chat that is nobody's.
        let shop = Member { by: "Another agent".into(), by_session: "x".into(), ..member("b", "Shop") };
        assert!(brief(&shop, &[shop.clone()], "", Path::new("n.md"), None).contains("Another agent created you, in a chat with the user.\nNobody else yet."));
    }

    #[test]
    fn one_leads_each_project() {
        let elsewhere = Member { folder: "C:\\Git\\Other".into(), leads: true, ..member("d", "Stranger") };
        let mut saved = Saved { members: vec![member("a", "Zone"), Member { folder: "c:/git/game/".into(), ..member("b", "Shop") }, elsewhere], ..Default::default() };
        let who = |s: &Saved| s.members.iter().filter(|m| m.leads).map(|m| m.id.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(make_lead(&mut saved, "a"), None);
        assert_eq!(make_lead(&mut saved, "b").as_deref(), Some("a"));
        assert_eq!(make_lead(&mut saved, "b"), None);
        assert_eq!(who(&saved), "b d");
        // From before, when it was a role.
        for m in &mut saved.members {
            (m.role, m.leads) = ("lead".into(), false);
        }
        saved.members[2].gone = true;
        let file = std::env::temp_dir().join(format!("crew-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
        let now = load(&file);
        std::fs::remove_file(file).unwrap();
        assert!(who(&now) == "a" && now.members.iter().all(|m| m.role.is_empty()));
    }

    #[test]
    fn a_new_chat_takes_the_place_of_the_last_one() {
        let mut m = Member { resting: true, ..member("a", "Lead") };
        goes_on_with(&mut m, "a2");
        assert_eq!((m.session().as_str(), m.chats.len(), m.resting), ("a2", 2, false));
        goes_on_with(&mut m, "a1");
        assert_eq!((m.session().as_str(), m.chats.join(" ")), ("a1", "a2 a1".to_string()));
        m.chat = None;
        assert!(m.session() == "crew:a" && m.is("crew:a") && m.is("a2") && !m.is("b1"));
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("crew-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("crew.json");
        assert_eq!(load(&file), Saved::default());
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(load(&file), Saved::default());
        assert_eq!(std::fs::read_to_string(dir.join("crew.broken")).unwrap(), "{ broken");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn needs_a_name_and_a_job() {
        assert_eq!(clean("  Shop \n agent ", "", " prices ").unwrap(), ("Shop agent".into(), "🤖".into(), "prices".into()));
        assert!(clean(" ", "🛒", "x").is_err() && clean("Shop", "🛒", " ").is_err());
        assert!(key("C:/Git/Game/") == key("c:\\git\\game"));
    }
}
