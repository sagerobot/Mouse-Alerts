//! Who may do heavy work on this PC, and when. Only decisions: measuring, telling and ending is the app's.
//!
//! There is no fixed number of places. A job starts when what it needs fits in the share of the PC that the
//! user gives to agents, so the same rules hold on a small laptop and a big workstation.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

pub use classify::Push;
use serde::{Deserialize, Serialize};

pub mod command;
pub mod safety;

use command::{Hint, Kind, Size};

const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

/// The PC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    pub cores: f64,
    pub ram: u64,
    /// 0 when the graphics have no memory of their own, and use the PC's.
    pub vram: u64,
}

/// What a job takes, or is expected to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub cores: f64,
    pub ram: u64,
    pub vram: u64,
    pub secs: u64,
}

/// How far the user lets agents push it.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub push: Push,
    /// At most this many heavy jobs, and of those this many games; 0 for no such limit.
    pub most_jobs: usize,
    pub most_games: usize,
}

/// The PC right now.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub ram_free: u64,
    pub vram_free: u64,
    /// Processors in use by anything that isn't a job: the user's own programs.
    pub others: f64,
}

/// Part of the processors for jobs, and of the memory that stays free.
pub fn share(push: Push) -> (f64, f64) {
    match push {
        Push::Light => (0.4, 0.3),
        Push::Normal => (0.7, 0.15),
        Push::AllOut => (1.0, 0.07),
    }
}

/// For projects that count their own runs (`limits.json`): how many without a window, and with one.
pub fn places(m: &Machine, l: &Limits) -> (usize, usize) {
    let (runs, windows) = match l.push {
        Push::Light => (0.2, 0.06),
        Push::Normal => (0.4, 0.125),
        Push::AllOut => (0.65, 0.25),
    };
    let by_memory = m.ram as f64 * (1.0 - share(l.push).1) / (3 * GB) as f64;
    let most = |n: f64, limit: usize| (n.round() as usize).clamp(1, if limit == 0 { usize::MAX } else { limit });
    let graphics = if m.vram == 0 { m.ram / 4 } else { m.vram } as f64 / GB as f64;
    (most((m.cores * runs).min(by_memory), l.most_jobs), most(graphics * windows, l.most_games))
}

/// What it will probably take, before it has ever run here: a guess that leaves room.
pub fn guess(kind: Option<Kind>, hint: &Hint, m: &Machine) -> Need {
    let (cores, ram, vram, secs) = match kind {
        Some(Kind::Build) => (0.35, 4 * GB, 0, 180),
        Some(Kind::Test) => (0.25, 2 * GB, 0, 180),
        Some(Kind::Render) => (0.35, 4 * GB, GB, 600),
        Some(Kind::Game) => (0.2, 3 * GB, 2 * GB, 600),
        Some(Kind::Install) => (0.1, GB / 2, 0, 60),
        None => (0.25, 2 * GB, 0, 300),
    };
    let times = match hint.size {
        Some(Size::Small) => 0.4,
        Some(Size::Large) => 2.0,
        _ => 1.0,
    };
    let part = |bytes: u64, of: u64| ((bytes as f64 * times) as u64).min(of * 2 / 5);
    Need {
        cores: (m.cores * cores * times).min(m.cores),
        ram: part(ram, m.ram) + if m.vram == 0 { part(vram, m.ram) } else { 0 },
        vram: part(vram, m.vram),
        secs: hint.secs.unwrap_or(secs),
    }
}

/// What a kind of job took before.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub runs: u32,
    /// What to expect of the next.
    #[serde(flatten)]
    pub took: Need,
    /// Number of the run it was last seen in, to forget the oldest.
    pub last: u64,
    /// The most memory and graphics memory of its last runs.
    #[serde(default)]
    peaks: Vec<(u64, u64)>,
}

/// So many runs say how much memory the next one takes.
const PEAKS: usize = 6;

/// What nearly all of them stayed under. One unusual run doesn't count once there are three.
fn usual(values: impl Iterator<Item = u64>) -> u64 {
    let mut values: Vec<u64> = values.collect();
    values.sort_unstable_by(|a, b| b.cmp(a));
    values.get(usize::from(values.len() > 2)).copied().unwrap_or(0)
}

const MOST_KNOWN: usize = 300;
/// From here on its history says how long it normally takes.
const SURE_RUNS: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct History {
    jobs: BTreeMap<String, Known>,
    count: u64,
    /// Which way of measuring it comes from.
    #[serde(default)]
    version: u32,
}

const VERSION: u32 = 3;

impl Default for History {
    fn default() -> Self {
        Self { jobs: BTreeMap::new(), count: 0, version: VERSION }
    }
}

impl History {
    /// Before version 2 a job often got the processes of others, and before 3 a line of commands counted as its first one,
    /// so what they seemed to take is worth nothing.
    pub fn upgraded(self) -> Self {
        if self.version < VERSION { Self::default() } else { self }
    }

    pub fn get(&self, key: &str) -> Option<&Known> {
        self.jobs.get(key)
    }

    fn learn(&mut self, key: &str, took: Need) {
        self.count += 1;
        let known = self.jobs.entry(key.into()).or_default();
        let (old, is_new) = (known.took, known.runs == 0);
        known.peaks.push((took.ram, took.vram));
        if known.peaks.len() > PEAKS {
            known.peaks.remove(0);
        }
        let mean = |old: f64, new: f64| if is_new { new } else { old * 0.6 + new * 0.4 };
        known.took = Need {
            cores: mean(old.cores, took.cores),
            ram: usual(known.peaks.iter().map(|p| p.0)),
            vram: usual(known.peaks.iter().map(|p| p.1)),
            secs: mean(old.secs as f64, took.secs as f64).round() as u64,
        };
        known.runs += 1;
        known.last = self.count;
        if self.jobs.len() > MOST_KNOWN {
            let oldest = self.jobs.iter().min_by_key(|(_, k)| k.last).map(|(key, _)| key.clone());
            self.jobs.remove(&oldest.unwrap_or_default());
        }
    }

    /// What to expect of a command that is `key` here.
    fn expect(&self, project: &str, key: &str, read: &command::Command, m: &Machine) -> Need {
        let guess = guess(read.kind, &read.hint, m);
        if let Some(known) = self.get(key) {
            let mut need = known.took;
            if read.hint.size == Some(Size::Small) {
                // It varies, and its agent says this is one of the smaller ones.
                let least = |of: fn(&(u64, u64)) -> u64| known.peaks.iter().map(of).min().unwrap_or(0);
                need.ram = need.ram.min(least(|p| p.0).max(guess.ram));
                need.vram = need.vram.min(least(|p| p.1).max(guess.vram));
            }
            return need;
        }
        // Never seen in this combination, but maybe what it is made of.
        read.parts.iter().filter_map(|part| self.get(&format!("{project}: {part}"))).fold(guess, |n, k| Need {
            cores: n.cores.max(k.took.cores), ram: n.ram.max(k.took.ram), vram: n.vram.max(k.took.vram),
            secs: if read.hint.secs.is_some() { n.secs } else { n.secs.max(k.took.secs) },
        })
    }
}

/// Whether it has to take turns. One of the usual heavy kinds does unless it is really small: many of those at once are much
/// too, and they would keep passing a bigger one that waits.
fn is_much(n: &Need, m: &Machine, kind: Option<Kind>) -> bool {
    let less = if kind.is_some() { 3 } else { 1 };
    n.ram > m.ram / 12 / less || n.vram > m.vram.max(m.ram / 4) / 8 / less || (n.cores > m.cores * 0.2 / less as f64 && n.secs >= 20)
}

/// A process some agent started, as measured.
#[derive(Debug, Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// With its arguments; empty where they don't matter, or can't be read.
    pub command: String,
    /// In 100 ns since 1601.
    pub started: u64,
    pub cores: f64,
    pub ram: u64,
    pub vram: u64,
    /// The agent it runs under; 0 for one that only works on files of the project.
    pub agent: u32,
    pub project: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Waiting,
    Running,
}

/// A job acting unlike itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Odd {
    Memory,
    Long,
    /// Still hard at work after its agent is done.
    Leftover,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: u64,
    pub session: String,
    pub project: String,
    /// The agent's process.
    pub agent: u32,
    pub key: String,
    words: HashSet<String>,
    pub hint: Hint,
    pub kind: Option<Kind>,
    /// Takes turns. Others are only watched, to learn which are heavy too.
    pub is_heavy: bool,
    pub state: State,
    /// Since when it waits or runs.
    pub since: Duration,
    /// The user said it goes first.
    first: bool,
    /// It went as the quick one, without room for it.
    squeezed: bool,
    /// Where it is in line: when it came, unless the lead of its project traded places among their own.
    place: Duration,
    /// While it waits: when its agent last held on for it. Its place is kept for a while.
    held: Duration,
    /// Its agent waits with a command of ours, and runs its own again once that is over.
    comes_back: bool,
    /// When its processes can start, on their clock.
    from: u64,
    pub expects: Need,
    /// Its processes: id and start.
    processes: HashMap<u32, u64>,
    /// Now, with the highest so far of memory, and the average of processors.
    pub uses: Need,
    pub peak: Need,
    /// Processors it used over the last minute or so.
    busy: f64,
    core_secs: f64,
    seen: Option<Duration>,
    /// Its agent says the command is over.
    is_done: bool,
    /// Since when it acts oddly, and whether anyone was told.
    odd: HashMap<Odd, Duration>,
    told: HashSet<Odd>,
}

/// A granted job that shows no process keeps its room this long: it may wait for an approval, or be over already.
const UNSEEN: Duration = Duration::from_secs(15);
const UNSEEN_GONE: Duration = Duration::from_secs(600);
/// Between two commands of one job there can be no process for a moment.
const GONE: Duration = Duration::from_secs(5);
/// A process that has nothing of the command in its own can still be the job's this soon after it began, in 100 ns.
const STARTS: u64 = 100_000_000;
/// What we expected still counts this long, until we see what it really takes.
const WARM_UP: Duration = Duration::from_secs(20);
/// Of memory it may take more later, so that counts for a third of the time it needs, within these.
const SETTLES: (u64, u64) = (60, 300);
/// Its agent stopped waiting and has this long to come back without losing its place.
const KEEP_PLACE: Duration = Duration::from_secs(600);
/// Its turn came while its agent was away. The room for it is only kept for the first part of that: it may never come.
const KEEP_TURN: Duration = Duration::from_secs(180);
const KEEP_ROOM: Duration = Duration::from_secs(60);
/// Smaller jobs may pass one that doesn't fit yet, but not forever.
const NO_PASSING: Duration = Duration::from_secs(300);
/// After that they are kept back when there will be room for it within half the time it has waited, within these.
/// Any longer, and the PC would stand idle for it.
const PATIENCE: (Duration, Duration) = (Duration::from_secs(600), Duration::from_secs(1800));
/// A quick job takes no longer. One of those at a time goes even when the PC is full: it would wait for hours otherwise.
const QUICK_SECS: u64 = 90;

/// Never a job's own, even when they start during one. Claude Code's add-on keeps one of our hook running.
const SERVERS: [&str; 5] = ["mouse-alerts-hook.exe", "conhost.exe", "rust-analyzer.exe", "gopls.exe", "clangd.exe"];

impl Job {
    /// What to count on for it.
    fn holds(&self, now: Duration) -> Need {
        if self.seen.is_none() {
            let room = if self.comes_back { KEEP_ROOM } else { UNSEEN };
            return if now.saturating_sub(self.since) < room { self.expects } else { Need::default() };
        }
        let ran = now.saturating_sub(self.since);
        let (ram, vram) = if self.is_done {
            (self.uses.ram, self.uses.vram)
        } else if ran.as_secs() < (self.expects.secs / 3).clamp(SETTLES.0, SETTLES.1) {
            (self.expects.ram.max(self.peak.ram), self.expects.vram.max(self.peak.vram))
        } else {
            // Running out of memory is worse than waiting, so half of what it took before stays its own.
            (self.peak.ram.max(self.expects.ram / 2), self.peak.vram)
        };
        Need { cores: if ran < WARM_UP { self.expects.cores } else { self.uses.cores.max(self.busy) }, ram, vram, secs: 0 }
    }

    /// How long it probably still runs.
    fn left(&self, now: Duration) -> Duration {
        let ran = now.saturating_sub(self.since);
        // One that takes longer than it should can go on for long.
        if self.is_done { Duration::ZERO } else { Duration::from_secs(self.expects.secs).checked_sub(ran).unwrap_or(ran / 2) }
    }

    pub fn pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.processes.keys().copied()
    }

    /// Its agent went away without it, so it isn't in line right now.
    pub fn is_away(&self, now: Duration) -> bool {
        self.state == State::Waiting && now.saturating_sub(self.held) > Duration::from_secs(5)
    }
}

/// Everything agents run or want to run.
#[derive(Default)]
pub struct Board {
    pub jobs: Vec<Job>,
    pub history: History,
    last_id: u64,
}

/// A job that nobody may pass anymore if that would make it wait longer.
struct Head {
    id: u64,
    short: &'static str,
    /// When there is room for it, and which jobs are over by then.
    within: Duration,
    over: Vec<u64>,
}

/// A command an agent is about to run.
pub struct Ask<'a> {
    pub session: &'a str,
    pub project: &'a str,
    pub agent: u32,
    pub command: &'a str,
}

impl Board {
    /// An agent wants to run something. It may at once unless the job it returns is waiting.
    /// `clock` is now on the clock of processes. `None`: nothing worth a look.
    pub fn ask(&mut self, ask: &Ask, m: &Machine, now: Duration, clock: u64) -> Option<u64> {
        let read = command::read(ask.command);
        if read.key.is_empty() {
            return None;
        }
        let key = format!("{}: {}", ask.project, read.key);
        // Back for the turn it was waiting for.
        if let Some(job) = self.jobs.iter_mut().find(|j| j.session == ask.session && j.key == key && match j.state {
            State::Waiting => j.is_away(now),
            State::Running => j.comes_back && now.saturating_sub(j.since) < KEEP_TURN,
        }) {
            (job.held, job.comes_back) = (now, false);
            if job.state == State::Running {
                (job.since, job.from) = (now, clock);
            }
            return Some(job.id);
        }
        let expects = self.history.expect(ask.project, &key, &read, m);
        let is_heavy = match self.history.get(&key) {
            Some(k) if k.runs >= 2 => is_much(&k.took, m, read.kind),
            Some(k) => read.kind.is_some() || is_much(&k.took, m, None),
            None => read.kind.is_some() || read.hint.size.is_some_and(|s| s != Size::Small)
                || read.parts.iter().filter_map(|part| self.history.get(&format!("{}: {part}", ask.project))).any(|k| is_much(&k.took, m, None)),
        };
        self.last_id += 1;
        self.jobs.push(Job {
            id: self.last_id, session: ask.session.into(), project: ask.project.into(), agent: ask.agent, key, words: command::words(ask.command),
            kind: read.kind, is_heavy, state: if is_heavy { State::Waiting } else { State::Running }, since: now, first: false, squeezed: false, place: now, held: now, comes_back: false,
            from: clock, expects, hint: read.hint, processes: HashMap::new(), uses: Need::default(),
            peak: Need::default(), busy: 0.0, core_secs: 0.0, seen: None, is_done: false, odd: HashMap::new(), told: HashSet::new(),
        });
        Some(self.last_id)
    }

    pub fn get(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    /// Its agent is still holding on for its turn; with `comes_back`, through a command of ours.
    pub fn hold_on(&mut self, id: u64, comes_back: bool, now: Duration) {
        if let Some(job) = self.get_mut(id).filter(|j| j.state == State::Waiting) {
            (job.held, job.comes_back) = (now, comes_back);
        }
    }

    /// Its agent doesn't want it anymore.
    pub fn forget(&mut self, id: u64) {
        self.jobs.retain(|j| j.id != id || j.state == State::Running);
    }

    /// The command came back. What it left running stays its own.
    pub fn done(&mut self, id: u64) {
        if let Some(job) = self.get_mut(id).filter(|j| j.state == State::Running) {
            job.is_done = true;
            if job.seen.is_none() {
                self.jobs.retain(|j| j.id != id); // over before we ever looked
            }
        }
    }

    pub fn go_first(&mut self, id: u64) {
        if let Some(job) = self.get_mut(id) {
            job.first = true;
        }
    }

    /// Put the waiting jobs of `project` in this order, those that `ids` leaves out after them. They only trade
    /// places among themselves, so nobody else waits longer or shorter. False if none of `ids` is one of them.
    pub fn reorder(&mut self, project: &str, ids: &[u64]) -> bool {
        let mut own: Vec<&mut Job> = self.jobs.iter_mut().filter(|j| j.state == State::Waiting && !j.first && j.project == project).collect();
        if !own.iter().any(|j| ids.contains(&j.id)) {
            return false;
        }
        own.sort_by_key(|j| j.place);
        let places: Vec<Duration> = own.iter().map(|j| j.place).collect();
        own.sort_by_key(|j| ids.iter().position(|id| *id == j.id).unwrap_or(ids.len()));
        for (job, place) in own.into_iter().zip(places) {
            job.place = place;
        }
        true
    }

    /// The jobs of `project` that wait, first to last.
    pub fn waiting(&self, project: &str, now: Duration) -> Vec<&Job> {
        self.line(now).into_iter().filter_map(|id| self.get(id)).filter(|j| j.project == project).collect()
    }

    /// How many are in front of it.
    pub fn in_front(&self, id: u64, now: Duration) -> usize {
        self.line(now).iter().take_while(|j| **j != id).count()
    }

    fn line(&self, now: Duration) -> Vec<u64> {
        let mut waiting: Vec<&Job> = self.jobs.iter().filter(|j| j.state == State::Waiting && !j.is_away(now)).collect();
        waiting.sort_by_key(|j| (!j.first, j.place));
        waiting.iter().map(|j| j.id).collect()
    }

    /// Match what runs to the jobs, and end those that are over. `secs` since the last time.
    pub fn observe(&mut self, all: &[Process], agents_open: &HashSet<u32>, now: Duration, secs: f64) {
        for job in &mut self.jobs {
            job.processes.retain(|pid, started| all.iter().any(|p| p.pid == *pid && p.started == *started));
        }
        let mut owner: HashMap<u32, usize> = self.jobs.iter().enumerate()
            .flat_map(|(i, j)| j.processes.keys().map(move |pid| (*pid, i))).collect();
        let mut sorted: Vec<&Process> = all.iter().collect();
        sorted.sort_by_key(|p| p.started); // parents before what they start
        for p in sorted {
            if owner.contains_key(&p.pid) || agents_open.contains(&p.pid) || SERVERS.contains(&p.name.to_lowercase().as_str()) {
                continue;
            }
            let of = owner.get(&p.parent).copied().or_else(|| {
                // Of its agent's jobs, the one whose command has most of this one's in it, and of those the one that began last
                // before it. Helpers run theirs in the same process, and a long script of one starts programs after another began.
                let words = command::words(&format!("{} {}", p.name, p.command));
                self.jobs.iter().enumerate()
                    .filter(|(_, j)| j.state == State::Running && !j.is_done && j.from <= p.started + 5_000_000)
                    .filter(|(_, j)| if p.agent == 0 { j.project == p.project && p.started < j.from + 300_000_000 } else { j.agent == p.agent })
                    .map(|(i, j)| (j.words.intersection(&words).count(), j.from, i))
                    .filter(|(same, from, _)| *same > 0 || p.started < from + STARTS)
                    .max().map(|(.., i)| i)
            });
            if let Some(i) = of {
                self.jobs[i].processes.insert(p.pid, p.started);
                owner.insert(p.pid, i);
            }
        }
        for (i, job) in self.jobs.iter_mut().enumerate().filter(|(_, j)| j.state == State::Running) {
            let mine = all.iter().filter(|p| owner.get(&p.pid) == Some(&i));
            let sum = mine.fold(Need::default(), |n, p| Need { cores: n.cores + p.cores, ram: n.ram + p.ram, vram: n.vram + p.vram, secs: 0 });
            job.uses = sum;
            if job.processes.is_empty() {
                continue;
            }
            job.busy = if job.seen.is_none() { sum.cores } else { job.busy + (sum.cores - job.busy) * (secs / 60.0).min(1.0) };
            job.seen = Some(now);
            job.core_secs += sum.cores * secs;
            let ran = now.saturating_sub(job.since).as_secs_f64().max(1.0);
            job.peak = Need {
                cores: job.core_secs / ran, ram: job.peak.ram.max(sum.ram), vram: job.peak.vram.max(sum.vram), secs: ran as u64,
            };
        }
        let mut over = Vec::new();
        self.jobs.retain(|j| {
            let is_open = j.agent == 0 || agents_open.contains(&j.agent);
            let stays = match (j.state, j.seen) {
                (State::Waiting, _) => is_open && now.saturating_sub(j.held) < KEEP_PLACE,
                (State::Running, None) => is_open && now.saturating_sub(j.since) < UNSEEN_GONE,
                (State::Running, Some(at)) => now.saturating_sub(at) < GONE && !(j.is_done && j.processes.is_empty()),
            };
            if !stays && j.seen.is_some() {
                over.push((j.key.clone(), j.peak));
            }
            stays
        });
        for (key, took) in over {
            self.history.learn(&key, took);
        }
    }

    /// Whether `need` fits next to what holds room already; if not, what is short.
    fn lacks(&self, job: &Job, m: &Machine, l: &Limits, n: &Now, now: Duration) -> Option<&'static str> {
        self.lacks_when(job, m, l, n, now, &[], None)
    }

    fn holding(&self, now: Duration) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(move |j| j.state == State::Running && j.is_heavy && j.holds(now) != Need::default())
    }

    /// The same once the jobs `over` are, and with one that waits now running too.
    #[allow(clippy::too_many_arguments)]
    fn lacks_when(&self, job: &Job, m: &Machine, l: &Limits, n: &Now, now: Duration, over: &[u64], with: Option<&Job>) -> Option<&'static str> {
        let (gone, running): (Vec<&Job>, Vec<&Job>) = self.holding(now).partition(|j| over.contains(&j.id));
        // Or a job too big for this PC would wait forever.
        if running.is_empty() && with.is_none() {
            return None;
        }
        if l.most_jobs > 0 && running.len() + usize::from(with.is_some()) >= l.most_jobs {
            return Some("jobs");
        }
        let games = running.iter().copied().chain(with).filter(|j| j.kind == Some(Kind::Game)).count();
        if l.most_games > 0 && job.kind == Some(Kind::Game) && games >= l.most_games {
            return Some("games");
        }
        let ram_free = n.ram_free + gone.iter().map(|j| j.uses.ram).sum::<u64>();
        let vram_free = n.vram_free + gone.iter().map(|j| j.uses.vram).sum::<u64>();
        let (part, keep) = share(l.push);
        let cores = (m.cores * part).min(m.cores - n.others);
        let mut taken = with.map_or(Need::default(), |j| j.expects);
        for j in &running {
            let holds = j.holds(now);
            taken.cores += holds.cores;
            taken.ram += holds.ram.saturating_sub(j.uses.ram); // what it has already isn't free anymore
            taken.vram += holds.vram.saturating_sub(j.uses.vram);
        }
        if taken.cores + job.expects.cores > cores * 1.02 {
            Some("processor")
        } else if taken.ram + job.expects.ram + (m.ram as f64 * keep) as u64 > ram_free {
            Some("memory")
        } else if m.vram > 0 && job.expects.vram > 0 && taken.vram + job.expects.vram + m.vram / 20 > vram_free {
            Some("graphics memory")
        } else {
            None
        }
    }

    /// When there will be room for a job that lacks `short` now: at the latest once nothing runs.
    fn head(&self, job: &Job, short: &'static str, m: &Machine, l: &Limits, n: &Now, now: Duration) -> Head {
        let mut ends: Vec<(Duration, u64)> = self.holding(now).map(|j| (j.left(now), j.id)).collect();
        ends.sort_unstable();
        let mut head = Head { id: job.id, short, within: Duration::ZERO, over: Vec::new() };
        for (left, id) in ends {
            head.over.push(id);
            head.within = left;
            if self.lacks_when(job, m, l, n, now, &head.over, None).is_none() {
                break;
            }
        }
        head
    }

    /// Whether `head` would have to wait longer if `job` went now.
    fn delays(&self, job: &Job, head: &Head, m: &Machine, l: &Limits, n: &Now, now: Duration) -> bool {
        let needs_it = match head.short {
            "graphics memory" => job.expects.vram > 0,
            "games" => job.kind == Some(Kind::Game),
            _ => true,
        };
        let secs = job.expects.secs.max(job.hint.secs.unwrap_or(0));
        needs_it && Duration::from_secs(secs * 3 / 2) > head.within
            && self.lacks_when(job, m, l, n, now, &head.over, self.get(head.id)).is_some()
    }

    /// Whether it can go as the one quick job next to a full PC. The memory it needs has to be free right now.
    fn squeezes_in(&self, job: &Job, short: &str, m: &Machine, n: &Now, now: Duration) -> bool {
        let is_quick = job.expects.secs.max(job.hint.secs.unwrap_or(0)) <= QUICK_SECS && job.expects.ram <= m.ram / 12 && job.expects.vram < GB / 4;
        is_quick && !matches!(short, "jobs" | "games") // the user's own limits
            && job.expects.ram + m.ram / 10 <= n.ram_free
            && !self.jobs.iter().any(|j| j.squeezed && j.state == State::Running && j.holds(now) != Need::default())
    }

    /// Let everyone go whose turn it is. True if anyone was.
    pub fn admit(&mut self, m: &Machine, l: &Limits, n: &Now, now: Duration, clock: u64) -> bool {
        let mut any = false;
        // The first that waits long enough for each thing there is too little of.
        let mut heads: Vec<Head> = Vec::new();
        for id in self.line(now) {
            let job = self.get(id).unwrap();
            let short = if job.first { None } else { self.lacks(job, m, l, n, now) };
            let is_behind = !job.first && heads.iter().any(|head| self.delays(job, head, m, l, n, now));
            let squeezed = (is_behind || short.is_some()) && self.squeezes_in(job, short.unwrap_or_default(), m, n, now);
            if squeezed || (short.is_none() && !is_behind) {
                let job = self.get_mut(id).unwrap();
                (job.state, job.since, job.from, job.squeezed) = (State::Running, now, clock, squeezed);
                any = true;
            } else if let Some(short) = short.filter(|short| heads.iter().all(|h| h.short != *short)) {
                let waited = now.saturating_sub(job.since);
                let head = self.head(job, short, m, l, n, now);
                if waited > NO_PASSING && head.within <= (waited / 2).clamp(PATIENCE.0, PATIENCE.1) {
                    heads.push(head);
                }
            }
        }
        any
    }

    /// What a waiting job waits for, to show.
    pub fn waits_for(&self, id: u64, m: &Machine, l: &Limits, n: &Now, now: Duration) -> &'static str {
        self.get(id).and_then(|job| self.lacks(job, m, l, n, now)).unwrap_or("its turn")
    }

    /// Jobs that have acted unlike themselves for a while and nobody was told about yet.
    pub fn odd(&mut self, m: &Machine, is_idle: impl Fn(&str) -> bool, now: Duration) -> Vec<(u64, Odd, String)> {
        const LASTING: Duration = Duration::from_secs(180);
        let mut found = Vec::new();
        for job in self.jobs.iter_mut().filter(|j| j.state == State::Running && j.seen.is_some()) {
            let known = self.history.jobs.get(&job.key).filter(|k| k.runs >= SURE_RUNS);
            let ran = now.saturating_sub(job.since).as_secs();
            let normal = known.map_or(job.expects, |k| k.took);
            let is_big = job.uses.ram > m.ram / 8 && job.uses.ram > normal.ram * 3 || (known.is_none() && job.uses.ram > m.ram * 2 / 5);
            // Without either, a long job is just a long job.
            let is_long = (known.is_some() || job.hint.secs.is_some())
                && !job.is_done && ran > (normal.secs * if known.is_some() { 3 } else { 4 }).max(normal.secs + 300);
            let is_left = is_idle(&job.session) && job.uses.cores > m.cores * 0.1;
            for (odd, is_so) in [(Odd::Memory, is_big), (Odd::Long, is_long), (Odd::Leftover, is_left)] {
                if !is_so {
                    job.odd.remove(&odd);
                    continue;
                }
                let since = *job.odd.entry(odd).or_insert(now);
                if now - since < LASTING || !job.told.insert(odd) {
                    continue;
                }
                let what = job.key.split_once(": ").map_or(job.key.as_str(), |(_, k)| k);
                let usually = known.map(|_| "It normally takes").unwrap_or("I expected");
                found.push((job.id, odd, match odd {
                    Odd::Memory => format!("Your job `{what}` is using {} of memory. {usually} {}.", size(job.uses.ram), size(normal.ram)),
                    Odd::Long => format!("Your job `{what}` has been running for {}. {usually} {}.", time(ran), time(normal.secs)),
                    Odd::Leftover => format!("`{what}` is still using {}% of the processor and {} of memory.",
                        (job.uses.cores * 100.0 / m.cores).round(), size(job.uses.ram)),
                }));
            }
        }
        found
    }

    /// The job to end when the PC is about to freeze: the one that takes most of what is short.
    pub fn worst(&self, short: safety::Short) -> Option<u64> {
        self.jobs.iter().filter(|j| !j.processes.is_empty()).max_by(|a, b| match short {
            safety::Short::Memory => a.uses.ram.cmp(&b.uses.ram),
            safety::Short::Processor => a.uses.cores.total_cmp(&b.uses.cores),
        }).map(|j| j.id)
    }
}

pub fn size(bytes: u64) -> String {
    if bytes < GB { format!("{} MB", bytes / MB) } else { format!("{:.1} GB", bytes as f64 / GB as f64) }
}

pub fn time(secs: u64) -> String {
    match secs {
        0..=89 => format!("{secs} seconds"),
        90..=5399 => format!("{} minutes", (secs + 30) / 60),
        _ => format!("{:.1} hours", secs as f64 / 3600.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Machine = Machine { cores: 4.0, ram: 8 * GB, vram: 0 };
    const BIG: Machine = Machine { cores: 16.0, ram: 64 * GB, vram: 16 * GB };

    fn at(secs: u64) -> Duration { Duration::from_secs(1000 + secs) }
    fn clock(secs: u64) -> u64 { (1000 + secs) * 10_000_000 }
    fn limits(push: Push) -> Limits { Limits { push, most_jobs: 0, most_games: 0 } }
    fn idle(m: &Machine) -> Now { Now { ram_free: m.ram * 6 / 10, vram_free: m.vram * 8 / 10, others: 0.0 } }

    fn ask(b: &mut Board, m: &Machine, session: &str, command: &str, secs: u64) -> u64 {
        b.ask(&Ask { session, project: "Game", agent: 7, command }, m, at(secs), clock(secs)).unwrap()
    }
    fn running(b: &Board) -> usize { b.jobs.iter().filter(|j| j.state == State::Running).count() }

    /// How many builds that take what we expect of them go at once.
    fn at_once(m: &Machine, push: Push) -> usize {
        let mut b = Board::default();
        for i in 0..20 {
            ask(&mut b, m, &format!("s{i}"), "cargo test # job: small", 0);
        }
        b.admit(m, &limits(push), &idle(m), at(0), clock(0));
        running(&b)
    }

    #[test]
    fn every_pc_gets_as_many_as_it_can_take_and_never_none() {
        for m in [LAPTOP, BIG, Machine { cores: 2.0, ram: 4 * GB, vram: 0 }, Machine { cores: 64.0, ram: 256 * GB, vram: 24 * GB }] {
            let [light, normal, all] = [Push::Light, Push::Normal, Push::AllOut].map(|p| at_once(&m, p));
            assert!(light >= 1 && light <= normal && normal <= all, "{m:?}: {light} {normal} {all}");
        }
        assert_eq!(places(&BIG, &limits(Push::Light)), (3, 1));
        assert_eq!(places(&BIG, &limits(Push::Normal)), (6, 2));
        assert_eq!(places(&BIG, &limits(Push::AllOut)), (10, 4));
        assert_eq!(places(&LAPTOP, &limits(Push::Light)), (1, 1));
    }

    #[test]
    fn one_can_always_go_but_a_second_waits_for_room() {
        let mut b = Board::default();
        let full = Now { ram_free: GB / 2, vram_free: 0, others: 3.5 };
        let big = ask(&mut b, &LAPTOP, "a", "blender -b x.blend # job: large", 0);
        let next = ask(&mut b, &LAPTOP, "b", "cargo build", 1);
        b.admit(&LAPTOP, &limits(Push::Light), &full, at(1), clock(1));
        assert_eq!(b.get(big).unwrap().state, State::Running);
        assert_eq!(b.get(next).unwrap().state, State::Waiting);
        assert_eq!(b.waits_for(next, &LAPTOP, &limits(Push::Light), &full, at(1)), "processor");
        b.go_first(next);
        b.admit(&LAPTOP, &limits(Push::Light), &full, at(2), clock(2));
        assert_eq!(b.get(next).unwrap().state, State::Running); // the user said so
    }

    #[test]
    fn a_hard_limit_holds_whatever_there_is_room_for() {
        let mut b = Board::default();
        for i in 0..4 {
            ask(&mut b, &BIG, &format!("s{i}"), "godot --path x # job: small", 0);
        }
        b.admit(&BIG, &Limits { most_games: 2, ..limits(Push::AllOut) }, &idle(&BIG), at(0), clock(0));
        assert_eq!(running(&b), 2);
    }

    #[test]
    fn a_big_job_isnt_passed_forever() {
        let mut b = Board::default();
        let l = Limits { most_jobs: 0, ..limits(Push::Normal) };
        ask(&mut b, &BIG, "a", "cargo build", 0);
        b.admit(&BIG, &l, &idle(&BIG), at(0), clock(0));
        let big = ask(&mut b, &BIG, "b", "blender -b x # job: large", 1);
        let small = ask(&mut b, &BIG, "c", "cargo test # job: small", 2);
        b.admit(&BIG, &l, &idle(&BIG), at(2), clock(2));
        assert_eq!((b.get(big).unwrap().state, b.get(small).unwrap().state), (State::Waiting, State::Running));
        let late = ask(&mut b, &BIG, "d", "cargo test # job: small", 10);
        for id in [big, late] {
            b.hold_on(id, false, at(400));
        }
        // Something is still running, as far as anyone can tell.
        b.jobs[0].seen = Some(at(400));
        b.jobs[0].busy = 5.0;
        b.admit(&BIG, &l, &idle(&BIG), at(400), clock(400));
        assert_eq!(b.get(late).unwrap().state, State::Waiting);
    }

    /// A job of `secs` runs since 0, one that needs the whole PC waits since 1, and `next` came at `t`. Whether each of
    /// those runs then.
    fn behind_a_big_one(secs: u64, t: u64, next: &[&str]) -> Vec<bool> {
        let mut b = Board::default();
        let l = limits(Push::Normal);
        b.history.learn("Game: bash long.sh", Need { cores: 4.0, ram: 4 * GB, vram: 0, secs });
        b.history.learn("Game: bash big.sh", Need { cores: 11.0, ram: 30 * GB, vram: 0, secs: 600 });
        ask(&mut b, &BIG, "a", "bash long.sh # job: large", 0);
        b.admit(&BIG, &l, &idle(&BIG), at(0), clock(0));
        let big = ask(&mut b, &BIG, "b", "bash big.sh # job: large", 1);
        let ids: Vec<u64> = next.iter().enumerate().map(|(i, c)| ask(&mut b, &BIG, &format!("s{i}"), c, t)).collect();
        b.jobs[0].seen = Some(at(t));
        b.jobs[0].busy = 4.0;
        b.hold_on(big, false, at(t));
        b.admit(&BIG, &l, &idle(&BIG), at(t), clock(t));
        assert_eq!(b.get(big).unwrap().state, State::Waiting);
        ids.iter().map(|id| b.get(*id).unwrap().state == State::Running).collect()
    }

    #[test]
    fn nobody_is_kept_back_for_a_job_that_cannot_start_for_long() {
        let next = ["cargo test # job: small, 30 min", "cargo test # job: small, 3 min"];
        // Over in 6 minutes: only what is over by then may still go.
        assert_eq!(behind_a_big_one(1000, 640, &next), [false, true]);
        // Hours to go, or stuck for hours already.
        assert_eq!(behind_a_big_one(9000, 640, &next), [true, true]);
        assert_eq!(behind_a_big_one(600, 7300, &next), [true, true]);
        // The longer it has waited, the more is done for it.
        assert_eq!(behind_a_big_one(9000, 7400, &next), [false, true]);
    }

    #[test]
    fn room_is_not_kept_for_long_for_an_agent_that_went_on_to_something_else() {
        let mut b = Board::default();
        let l = Limits { most_jobs: 1, ..limits(Push::Normal) };
        let gone = ask(&mut b, &BIG, "a", "cargo build", 0);
        b.hold_on(gone, true, at(0));
        let next = ask(&mut b, &BIG, "b", "cargo build", 1);
        b.admit(&BIG, &l, &idle(&BIG), at(1), clock(1));
        b.hold_on(next, false, at(62));
        b.admit(&BIG, &l, &idle(&BIG), at(62), clock(62));
        assert_eq!(b.get(next).unwrap().state, State::Running);
        assert_eq!(ask(&mut b, &BIG, "a", "cargo build", 90), gone); // late, but the turn is still its own
    }

    #[test]
    fn one_whose_agent_hung_up_keeps_nobody_back() {
        let mut b = Board::default();
        ask(&mut b, &BIG, "a", "blender -b x # job: large", 0); // hangs up right away
        let next = ask(&mut b, &BIG, "b", "blender -b y # job: large", 400);
        b.admit(&BIG, &limits(Push::Normal), &idle(&BIG), at(400), clock(400));
        assert_eq!(b.get(next).unwrap().state, State::Running);
        assert_eq!(running(&b), 1);
    }

    #[test]
    fn one_unusual_run_is_soon_forgotten() {
        let mut h = History::default();
        let mut learn = |ram, vram| {
            h.learn("Game: node a.js", Need { cores: 1.0, ram, vram, secs: 60 });
            let took = h.get("Game: node a.js").unwrap().took;
            (took.ram, took.vram)
        };
        assert_eq!(learn(GB, 0), (GB, 0));
        assert_eq!(learn(9 * GB, 9 * GB), (9 * GB, 9 * GB)); // who knows yet
        assert_eq!(learn(GB, 0), (GB, 0));
        assert_eq!(learn(9 * GB, 0).0, 9 * GB); // that is no exception anymore
        for _ in 0..4 { learn(GB, 0); }
        assert_eq!(learn(GB, 0), (GB, 0));
    }

    #[test]
    fn a_line_of_commands_is_not_its_first_one() {
        let mut b = Board::default();
        for _ in 0..3 {
            b.history.learn("Game: node seed.js + bash film.sh", Need { cores: 2.0, ram: 9 * GB, vram: 9 * GB, secs: 900 });
            b.history.learn("Game: bash film.sh", Need { cores: 2.0, ram: 8 * GB, vram: 7 * GB, secs: 800 });
        }
        let id = ask(&mut b, &BIG, "a", "node seed.js X", 0);
        assert!(!b.get(id).unwrap().is_heavy);
        // One that was never seen is as big as what we know of it.
        let id = ask(&mut b, &BIG, "b", "node other.js; bash film.sh", 0);
        let job = b.get(id).unwrap();
        assert!(job.is_heavy && job.expects.vram == 7 * GB && job.expects.secs == 800, "{job:?}");
    }

    #[test]
    fn small_ones_of_a_job_that_varies_are_taken_at_their_word() {
        let mut b = Board::default();
        for ram in [9, 2, 9, 3] {
            b.history.learn("Game: node run.js", Need { cores: 1.0, ram: ram * GB, vram: 0, secs: 300 });
        }
        let mut expects = |command: &str| { let id = ask(&mut b, &BIG, command, command, 0); b.get(id).unwrap().expects.ram };
        assert_eq!(expects("node run.js"), 9 * GB);
        assert_eq!(expects("node run.js # job: small, 3 min"), 2 * GB);
    }

    #[test]
    fn one_that_waits_for_graphics_memory_only_keeps_back_those_that_need_it() {
        let mut b = Board::default();
        let l = limits(Push::AllOut);
        b.history.learn("Game: node run.js", Need { cores: 1.5, ram: 6 * GB, vram: 0, secs: 400 });
        ask(&mut b, &BIG, "a", "node tools/godot/run.js", 0);
        b.admit(&BIG, &l, &idle(&BIG), at(0), clock(0));
        b.jobs[0].seen = Some(at(400)); // it waits for something of its own
        let full = Now { vram_free: GB, ..idle(&BIG) };
        let window = ask(&mut b, &BIG, "b", "node tools/godot/run.js --window", 1);
        let next = ask(&mut b, &BIG, "c", "node tools/godot/run.js --window # job: small", 2);
        let headless = ask(&mut b, &BIG, "d", "node tools/godot/run.js", 3);
        b.jobs.iter_mut().for_each(|j| j.held = at(400));
        b.admit(&BIG, &l, &full, at(400), clock(400));
        assert_eq!([window, next, headless].map(|id| b.get(id).unwrap().state), [State::Waiting, State::Waiting, State::Running]);
        b.admit(&BIG, &l, &idle(&BIG), at(401), clock(401));
        assert_eq!([window, next].map(|id| b.get(id).unwrap().state), [State::Running, State::Running]);
    }

    #[test]
    fn room_that_a_job_does_not_use_is_free_again_after_a_while() {
        let mut b = Board::default();
        b.history.learn("Game: python train.py", Need { cores: 1.0, ram: 8 * GB, vram: 9 * GB, secs: 600 });
        for _ in 0..2 {
            b.history.learn("Game: python train.py", Need { cores: 1.0, ram: 8 * GB, vram: 9 * GB, secs: 600 });
        }
        let id = ask(&mut b, &BIG, "a", "python train.py", 0);
        b.admit(&BIG, &limits(Push::AllOut), &idle(&BIG), at(0), clock(0));
        let open = HashSet::from([7]);
        let uses = |vram, cores| Process { vram, name: "python.exe".into(), ..process(10, 7, 1, cores, GB) };
        b.observe(&[uses(3 * GB, 8.0)], &open, at(100), 2.0);
        assert_eq!(b.get(id).unwrap().holds(at(100)).vram, 9 * GB);
        assert_eq!(b.get(id).unwrap().holds(at(100)).cores, 8.0);
        for t in (102..=400).step_by(2) {
            b.observe(&[uses(GB, 0.0)], &open, at(t), 2.0);
        }
        let holds = b.get(id).unwrap().holds(at(400));
        assert_eq!((holds.ram, holds.vram), (4 * GB, 3 * GB)); // its peak in this run
        assert!(holds.cores < 0.1, "{holds:?}");
    }

    #[test]
    fn many_smaller_tests_do_not_keep_passing_a_bigger_job() {
        let mut b = Board::default();
        for _ in 0..3 {
            b.history.learn("Game: cargo test", Need { cores: 1.3, ram: 4 * GB, vram: 0, secs: 300 });
        }
        let l = limits(Push::AllOut);
        ask(&mut b, &BIG, "a", "cargo test", 0);
        let export = ask(&mut b, &BIG, "b", "cargo build # job: large", 0);
        let full = Now { others: 14.0, ..idle(&BIG) };
        b.admit(&BIG, &l, &full, at(0), clock(0));
        (b.jobs[0].seen, b.jobs[0].busy) = (Some(at(400)), 1.3);
        let small = ask(&mut b, &BIG, "c", "cargo test", 400);
        b.hold_on(export, false, at(400));
        b.admit(&BIG, &l, &full, at(400), clock(400));
        assert_eq!([export, small].map(|id| b.get(id).unwrap().state), [State::Waiting; 2]);
        b.admit(&BIG, &l, &idle(&BIG), at(402), clock(402));
        assert_eq!(b.get(export).unwrap().state, State::Running);
    }

    #[test]
    fn a_program_counts_for_the_job_whose_command_it_is_part_of() {
        let mut b = Board::default();
        let script = ask(&mut b, &BIG, "a", "for t in a b; do node tools/godot/run.js $t; node tools/godot/run.js t_look --window; done", 0);
        let import = ask(&mut b, &BIG, "b", "cd x; nohup node tools/godot/run.js --import > a.log &", 5);
        for id in [script, import] {
            b.go_first(id);
        }
        b.admit(&BIG, &limits(Push::AllOut), &idle(&BIG), at(5), clock(5));
        b.get_mut(script).unwrap().from = clock(0);
        let start = |pid, name: &str, command: &str, secs| Process { name: name.into(), command: command.into(), ..process(pid, 7, secs, 1.0, GB) };
        b.observe(&[
            start(10, "node.exe", "\"node\" tools/godot/run.js t_look --window", 60), start(11, "node.exe", "\"node\" tools/godot/run.js --import", 6),
            start(12, "helper.exe", "", 7), start(13, "strange.exe", "strange.exe x", 60),
        ], &HashSet::from([7]), at(61), 1.0);
        assert_eq!(b.get(script).unwrap().pids().collect::<Vec<_>>(), [10]);
        assert_eq!(b.get(import).unwrap().pids().collect::<HashSet<_>>(), HashSet::from([11, 12]));
    }

    #[test]
    fn wrong_old_measurements_are_dropped_once() {
        let old = r#"{"jobs":{"a":{"runs":9,"cores":1.0,"ram":9,"vram":9,"secs":9,"last":1}},"count":2}"#;
        let mut history = serde_json::from_str::<History>(old).unwrap().upgraded();
        assert!(history.get("a").is_none());
        history.learn("c", Need { vram: 5, ..Need::default() });
        let again: History = serde_json::from_str(&serde_json::to_string(&history).unwrap()).unwrap();
        assert_eq!(again.upgraded().get("c").unwrap().took.vram, 5);
    }

    #[test]
    fn a_quick_job_goes_even_when_the_pc_is_full_but_one_at_a_time() {
        let l = limits(Push::AllOut);
        let full = Now { ram_free: 16 * GB, vram_free: 0, others: 16.0 };
        let board = |commands: &[&str]| {
            let mut b = Board::default();
            b.history.learn("Game: tsc", Need { cores: 1.0, ram: GB, vram: 0, secs: 14 });
            ask(&mut b, &BIG, "big", "blender -b x # job: large, 600 min", 0);
            b.admit(&BIG, &l, &idle(&BIG), at(0), clock(0));
            b.jobs[0].seen = Some(at(0)); // and there it stays
            ask(&mut b, &BIG, "next", "blender -b y # job: large, 600 min", 1);
            let ids: Vec<u64> = commands.iter().enumerate().map(|(i, c)| ask(&mut b, &BIG, &format!("s{i}"), c, 2)).collect();
            b.jobs.iter_mut().for_each(|j| j.held = at(4000));
            (b, ids)
        };
        let runs = |b: &Board, ids: &[u64]| ids.iter().map(|id| b.get(*id).is_some_and(|j| j.state == State::Running)).collect::<Vec<_>>();

        // Behind a big one that nobody may pass anymore.
        let (mut b, ids) = board(&["tsc", "cargo test # job: small, 1 min", "cargo test # job: small", "tsc # job: small, 10 min"]);
        b.admit(&BIG, &l, &full, at(4000), clock(4000));
        assert_eq!(runs(&b, &ids), [true, false, false, false]);
        b.admit(&BIG, &l, &full, at(4002), clock(4002));
        assert_eq!(runs(&b, &ids), [true, false, false, false]);
        // The next one when that is over, but never one that takes long or doesn't say.
        for _ in 0..3 {
            b.jobs.retain(|j| !j.squeezed);
            b.admit(&BIG, &l, &full, at(4003), clock(4003));
        }
        assert_eq!(b.jobs.iter().filter(|j| j.state == State::Waiting).map(|j| j.id).collect::<Vec<_>>(), [2, ids[2], ids[3]]);

        // Not without the memory for it, nor past a limit of the user.
        let (mut b, ids) = board(&["tsc"]);
        b.admit(&BIG, &l, &Now { ram_free: 7 * GB, ..full }, at(4000), clock(4000));
        assert_eq!(runs(&b, &ids), [false]);
        b.admit(&BIG, &Limits { most_jobs: 1, ..l }, &full, at(4000), clock(4000));
        assert_eq!(runs(&b, &ids), [false]);
    }

    fn process(pid: u32, parent: u32, secs: u64, cores: f64, ram: u64) -> Process {
        Process { pid, parent, name: "x.exe".into(), command: String::new(), started: clock(secs), cores, ram, vram: 0, agent: 7, project: "Game".into() }
    }

    #[test]
    fn a_job_is_its_processes_and_what_they_start() {
        let mut b = Board::default();
        let open = HashSet::from([7]);
        let one = ask(&mut b, &BIG, "a", "python train.py", 0); // nothing known about it: watched only
        assert_eq!(b.get(one).unwrap().state, State::Running);
        let mut all = vec![process(6, 1, 0, 1.0, GB), process(10, 7, 1, 1.0, GB), process(11, 10, 2, 7.0, 9 * GB), Process { agent: 8, ..process(12, 8, 2, 9.0, GB) }];
        all[0].started = clock(0) - 100_000_000; // there before the job
        for t in 2..40 {
            b.observe(&all, &open, at(t), 1.0);
        }
        let job = b.get(one).unwrap();
        assert_eq!((job.uses.cores, job.uses.ram), (8.0, 10 * GB));
        b.observe(&[], &open, at(41), 1.0);
        assert_eq!(b.jobs.len(), 1); // maybe between two commands
        b.observe(&[], &open, at(46), 1.0);
        assert!(b.jobs.is_empty());
        // Now it is known to be heavy, and by how much.
        let again = ask(&mut b, &BIG, "a", "python train.py --more", 50);
        let job = b.get(again).unwrap();
        assert!(job.is_heavy && job.state == State::Waiting && job.expects.ram == 10 * GB, "{job:?}");
    }

    #[test]
    fn our_own_helper_does_not_keep_a_job_going() {
        let mut b = Board::default();
        ask(&mut b, &BIG, "a", "cargo build", 0);
        b.admit(&BIG, &limits(Push::AllOut), &idle(&BIG), at(0), clock(0));
        let listens = Process { name: "mouse-alerts-hook.exe".into(), ..process(11, 7, 2, 0.0, GB / 100) };
        b.observe(&[process(10, 7, 1, 2.0, GB), listens.clone()], &HashSet::from([7]), at(2), 1.0);
        b.observe(&[listens], &HashSet::from([7]), at(20), 1.0);
        assert!(b.jobs.is_empty());
    }

    #[test]
    fn a_lead_only_moves_the_jobs_of_its_own_project() {
        let mut b = Board::default();
        let mut add = |project: &str, session: &str, secs: u64| b.ask(&Ask { session, project, agent: 7, command: "cargo build" }, &BIG, at(secs), clock(secs)).unwrap();
        let (a, other, c, d) = (add("Game", "a", 0), add("Site", "b", 1), add("Game", "c", 2), add("Game", "d", 3));
        assert!(b.reorder("Game", &[d, other, 99]));
        assert_eq!(b.line(at(4)), [d, other, a, c]);
        assert_eq!(b.waiting("Game", at(4)).iter().map(|j| j.id).collect::<Vec<_>>(), [d, a, c]);
        assert!(!b.reorder("Game", &[other]));
        b.go_first(c); // the user's word counts more
        b.reorder("Game", &[a, d, c]);
        assert_eq!(b.line(at(4)), [c, a, other, d]);
        // The first in line starts, whatever the lead put there.
        b.admit(&BIG, &Limits { push: Push::AllOut, most_jobs: 1, most_games: 0 }, &idle(&BIG), at(4), clock(4));
        assert_eq!(b.get(c).unwrap().state, State::Running);
        assert_eq!(b.waiting("Game", at(4)).len(), 2);
    }

    #[test]
    fn what_we_measured_beats_what_the_agent_says() {
        let mut b = Board::default();
        b.history.learn("Game: cargo test", Need { cores: 6.0, ram: 9 * GB, vram: 0, secs: 50 });
        let id = ask(&mut b, &BIG, "a", "cargo test # job: small, 1 min", 0);
        assert_eq!(b.get(id).unwrap().expects.ram, 9 * GB);
        for _ in 0..3 {
            b.history.learn("Game: cargo check", Need { cores: 1.0, ram: GB / 4, vram: 0, secs: 2 });
        }
        let id = ask(&mut b, &BIG, "a", "cargo check", 0);
        assert!(!b.get(id).unwrap().is_heavy); // light after all
    }

    #[test]
    fn coming_back_keeps_the_place_and_the_turn() {
        let mut b = Board::default();
        ask(&mut b, &LAPTOP, "a", "cargo build", 0);
        b.admit(&LAPTOP, &limits(Push::Light), &idle(&LAPTOP), at(0), clock(0));
        let id = ask(&mut b, &LAPTOP, "b", "cargo build", 1);
        b.observe(&[], &HashSet::from([7]), at(200), 1.0);
        assert!(b.get(id).unwrap().is_away(at(200)));
        assert_eq!(ask(&mut b, &LAPTOP, "b", "cargo build --release", 201), id);
        b.hold_on(id, true, at(203));
        b.admit(&LAPTOP, &limits(Push::Light), &idle(&LAPTOP), at(203), clock(203));
        assert_eq!(ask(&mut b, &LAPTOP, "b", "cargo build", 230), id); // its turn came while it was away
        assert_eq!(b.get(id).unwrap().state, State::Running);
        assert_ne!(ask(&mut b, &LAPTOP, "b", "cargo build", 235), id); // that turn is taken: this is another one
    }

    #[test]
    fn says_once_when_a_job_acts_unlike_itself() {
        let mut b = Board::default();
        let open = HashSet::from([7]);
        let id = ask(&mut b, &BIG, "a", "blender -b x # job: small, 2 min", 0);
        b.admit(&BIG, &limits(Push::Normal), &idle(&BIG), at(0), clock(0));
        let mut said = Vec::new();
        for t in (2..1200).step_by(2) {
            b.observe(&[process(10, 7, 1, 2.0, if t > 100 { 14 * GB } else { GB })], &open, at(t), 2.0);
            said.extend(b.odd(&BIG, |_| false, at(t)).into_iter().map(|(job, odd, text)| { assert_eq!(job, id); (t, odd, text) }));
        }
        assert_eq!(said.iter().map(|(t, odd, _)| (*t, *odd)).collect::<Vec<_>>(), [(282, Odd::Memory), (662, Odd::Long)]);
        assert_eq!(said[0].2, "Your job `blender x` is using 14.0 GB of memory. I expected 1.6 GB.");
        assert_eq!(b.worst(safety::Short::Memory), Some(id));
    }

    #[test]
    fn a_plain_job_that_takes_long_is_no_news() {
        let mut b = Board::default();
        ask(&mut b, &BIG, "a", "cargo build", 0);
        b.admit(&BIG, &limits(Push::Normal), &idle(&BIG), at(0), clock(0));
        for t in (2..4000).step_by(2) {
            b.observe(&[process(10, 7, 1, 0.5, GB)], &HashSet::from([7]), at(t), 2.0);
            assert_eq!(b.odd(&BIG, |_| false, at(t)), []);
        }
    }

    #[test]
    fn a_job_of_an_agent_that_is_gone_is_gone_too() {
        let mut b = Board::default();
        ask(&mut b, &BIG, "a", "cargo build", 0);
        b.observe(&[], &HashSet::new(), at(2), 1.0);
        assert!(b.jobs.is_empty());
    }
}
