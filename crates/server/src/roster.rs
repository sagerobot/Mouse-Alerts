//! Which agents are running and what each is doing, for the dock.
//!
//! Our add-ons say when a session starts working, needs the user or stops ([`AgentStatus`]); its
//! "waiting for you" notification brings what it said. A session is listed from its first turn until
//! it says goodbye or its process is gone.

use protocol::{AgentState, AgentStatus, Request};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Working,
    /// Needs an approval or an answer to go on.
    Asking,
    /// Finished its turn; the user is next.
    Done,
    /// Stopped without finishing: the user interrupted it.
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub session: String,
    pub project: String,
    /// What the session is called, when the agent names it.
    pub title: String,
    pub doing: Doing,
    /// When it started doing that, in ms since 1970.
    pub since: u64,
    pub pid: u32,
    /// When that process started: another one can get the same `pid` later.
    pub started: u64,
    /// When the newest status was sent. They come over separate connections, so not always in order.
    at: u64,
    /// The user has dealt with what it said last.
    #[serde(skip)]
    pub seen: bool,
    /// The user doesn't want to see it; it goes on all the same.
    #[serde(default)]
    pub hidden: bool,
    /// The notification it finished with, to show again.
    #[serde(skip)]
    pub turn: Option<Request>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    Updated,
    /// It needed the user and no longer does, so whatever it asked was answered somewhere.
    Answered,
}

#[derive(Default)]
pub struct Roster {
    /// In order of appearance, so nothing moves under the mouse.
    pub agents: Vec<Agent>,
}

impl Roster {
    pub fn get(&self, session: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.session == session)
    }

    fn get_mut(&mut self, session: &str) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.session == session)
    }

    /// List `session`, which runs in the background, before its first turn. False if it already is.
    pub fn add(&mut self, session: &str, project: &str, pid: u32, started: u64, now: u64) -> bool {
        if self.get(session).is_some() {
            return false;
        }
        self.agents.push(Agent {
            session: session.into(), project: project.into(), title: String::new(), doing: Doing::Done, since: now,
            pid, started, at: 0, seen: true, hidden: false, turn: None,
        });
        true
    }

    /// `started`: looks up when the process with a given id started; 0 if it can't tell.
    pub fn status(&mut self, s: AgentStatus, now: u64, started: impl Fn(u32) -> u64) -> Change {
        let doing = match s.state {
            AgentState::Gone => {
                let before = self.agents.len();
                self.agents.retain(|a| a.session != s.session_id);
                return if self.agents.len() < before { Change::Updated } else { Change::None };
            }
            AgentState::Working => Doing::Working,
            AgentState::Waiting => Doing::Asking,
            AgentState::Idle => Doing::Stopped,
        };
        let Some(agent) = self.get_mut(&s.session_id) else {
            if doing != Doing::Stopped {
                let new = Agent {
                    session: s.session_id, project: s.project, title: s.title, doing, since: now,
                    pid: s.pid, started: started(s.pid), at: s.at, seen: false, hidden: false, turn: None,
                };
                // A program runs one session at a time: this one follows on the one before (`/clear`).
                match self.agents.iter_mut().find(|a| a.started != 0 && (a.pid, a.started) == (new.pid, new.started)) {
                    Some(before) => *before = new,
                    None => self.agents.push(new),
                }
                return Change::Updated;
            }
            return Change::None; // opened, but not used yet
        };
        if s.at < agent.at {
            return Change::None;
        }
        agent.at = s.at;
        if agent.pid != s.pid {
            (agent.pid, agent.started) = (s.pid, started(s.pid)); // resumed in another terminal
        }
        let renamed = !s.title.is_empty() && agent.title != s.title; // it may not know it yet
        if renamed {
            agent.title = s.title;
        }
        // It also goes idle after finishing, which the notification already said.
        if agent.doing == doing || (agent.doing == Doing::Done && doing == Doing::Stopped) {
            return if renamed { Change::Updated } else { Change::None };
        }
        let answered = agent.doing == Doing::Asking;
        agent.doing = doing;
        agent.since = now;
        agent.turn = None;
        if answered { Change::Answered } else { Change::Updated }
    }

    /// A session finished its turn with notification `req`. False when we don't know that session.
    pub fn finished(&mut self, req: &Request, now: u64) -> bool {
        let Some(agent) = self.get_mut(&req.session_id) else { return false };
        agent.doing = Doing::Done;
        agent.since = now;
        agent.seen = false;
        agent.turn = Some(req.clone());
        true
    }

    /// Take `session` out of sight, or bring it back. True if that changed anything.
    pub fn hide(&mut self, session: &str, hidden: bool) -> bool {
        self.get_mut(session).is_some_and(|a| std::mem::replace(&mut a.hidden, hidden) != hidden)
    }

    pub fn seen(&mut self, session: &str) -> bool {
        self.get_mut(session).is_some_and(|a| !std::mem::replace(&mut a.seen, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(session: &str, state: AgentState, at: u64) -> AgentStatus {
        AgentStatus {
            session_id: session.into(), state, at, project: "p".into(), project_dir: String::new(), title: String::new(), pid: 7,
        }
    }

    fn doing(r: &Roster) -> Vec<Doing> {
        r.agents.iter().map(|a| a.doing).collect()
    }

    #[test]
    fn follows_a_turn_from_start_to_finish() {
        use AgentState::*;
        let mut r = Roster::default();
        assert_eq!(r.status(status("a", Idle, 1), 1, |_| 5), Change::None);
        assert!(r.agents.is_empty()); // not used yet
        assert_eq!(r.status(status("a", Working, 2), 2, |_| 5), Change::Updated);
        assert_eq!(r.status(status("a", Waiting, 3), 3, |_| 5), Change::Updated);
        assert_eq!(doing(&r), [Doing::Asking]);
        assert_eq!(r.status(status("a", Working, 4), 4, |_| 5), Change::Answered);
        let req = Request { session_id: "a".into(), last_message: "Done.".into(), ..Default::default() };
        assert!(r.finished(&req, 9));
        assert_eq!(r.status(status("a", Idle, 5), 10, |_| 5), Change::None);
        assert_eq!((doing(&r), r.agents[0].since), (vec![Doing::Done], 9));
        assert_eq!(r.agents[0].turn.as_ref().unwrap().last_message, "Done.");
        assert!(r.seen("a") && !r.seen("a"));
        r.status(status("a", Working, 6), 11, |_| 5);
        assert!(r.agents[0].turn.is_none());
        assert_eq!(r.status(status("a", Gone, 7), 12, |_| 5), Change::Updated);
        assert!(r.agents.is_empty());
    }

    #[test]
    fn a_new_session_in_the_same_program_replaces_the_old_one() {
        use AgentState::*;
        let mut r = Roster::default();
        let sessions = |r: &Roster| r.agents.iter().map(|a| a.session.clone()).collect::<Vec<_>>();
        r.status(status("a", Working, 1), 1, |_| 5);
        r.status(AgentStatus { pid: 8, ..status("other", Working, 2) }, 2, |_| 5);
        r.status(status("b", Working, 3), 3, |_| 5);
        assert_eq!(sessions(&r), ["b", "other"]);
        r.status(status("c", Working, 4), 4, |_| 6); // the number was used again
        assert_eq!(sessions(&r), ["b", "other", "c"]);
    }

    #[test]
    fn a_status_that_was_overtaken_changes_nothing() {
        use AgentState::*;
        let mut r = Roster::default();
        r.status(status("a", Working, 1), 1, |_| 5);
        r.status(status("a", Working, 5), 5, |_| 5);
        assert_eq!(r.status(status("a", Waiting, 4), 6, |_| 5), Change::None);
        assert_eq!(doing(&r), [Doing::Working]);
    }

    #[test]
    fn stopping_early_is_not_finishing_and_unknown_sessions_stay_out() {
        use AgentState::*;
        let mut r = Roster::default();
        r.status(status("a", Working, 1), 1, |_| 5);
        r.status(status("a", Idle, 2), 2, |_| 5);
        assert_eq!(doing(&r), [Doing::Stopped]);
        assert!(!r.finished(&Request { session_id: "b".into(), ..Default::default() }, 3));
        assert_eq!(r.agents.len(), 1);
    }
}
