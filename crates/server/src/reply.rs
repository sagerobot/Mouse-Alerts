//! Carries what the user types in the box back to the agent session that asked.
//!
//! Two connections meet here, matched by session id: the alert (which never
//! waits) and the wait for a reply (from our add-on in the agent, which arrives a moment later and
//! holds on until the alert ends). Newer add-ons also keep a line open all the time, for what the
//! user writes in the chat window.

use protocol::ReplyAnswer;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// How long a wait may exist without an alert. The alert is normally here first; if it isn't by
/// now, it was suppressed.
const GRACE: Duration = Duration::from_millis(500);
/// Longest single wait. Claude Code ends the mod's process after 600 s, so ask it to call again.
const HOLD: Duration = Duration::from_secs(540);
/// How long to look for the session when the user presses Send.
const FIND_SESSION: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    /// How many alerts are queued or showing, per session.
    alerts: HashMap<String, u32>,
    waiting: HashMap<String, oneshot::Sender<Reply>>,
    /// The lines that are always open.
    listening: HashMap<String, oneshot::Sender<Reply>>,
    /// Those of them that can keep their cache warm.
    warmers: HashSet<String>,
    /// What the agent expects the user to answer its alert with.
    guesses: HashMap<String, String>,
}

/// What the user sends back.
#[derive(Debug, Default)]
pub struct Reply {
    pub text: String,
    /// Paths of the attached pictures.
    pub pictures: Vec<String>,
    /// Nothing to say: the session has to close.
    pub end: bool,
    /// Nothing to say: it has to use its cache.
    pub warm: bool,
}

#[derive(Default)]
pub struct ReplyDesk {
    state: Mutex<State>,
}

impl ReplyDesk {
    /// Declare that `session` has an alert the user could reply to, until the guard is dropped.
    pub fn alert(self: &Arc<Self>, session: &str) -> OpenAlert {
        *self.state.lock().unwrap().alerts.entry(session.to_string()).or_default() += 1;
        OpenAlert { desk: self.clone(), session: session.to_string() }
    }

    /// Keep the agent's guess at the user's answer while `session`'s alert lasts. False without one.
    pub fn guess(&self, session: &str, text: String) -> bool {
        let mut st = self.state.lock().unwrap();
        let open = st.alerts.contains_key(session);
        if open {
            st.guesses.insert(session.to_string(), text);
        }
        open
    }

    pub fn guessed(&self, session: &str) -> Option<String> {
        self.state.lock().unwrap().guesses.get(session).cloned()
    }

    /// `session`'s alert is about a newer turn now.
    pub fn forget_guess(&self, session: &str) {
        self.state.lock().unwrap().guesses.remove(session);
    }

    /// Wait for the user's reply to `session`'s alert.
    pub async fn wait(&self, session: &str) -> ReplyAnswer {
        let (tx, mut rx) = oneshot::channel();
        // Dropping an earlier sender ends that wait: only a session's newest one counts.
        self.state.lock().unwrap().waiting.insert(session.to_string(), tx);
        if let Ok(r) = timeout(GRACE, &mut rx).await {
            return answer(r);
        }
        if !self.state.lock().unwrap().alerts.contains_key(session) {
            return ReplyAnswer::default();
        }
        match timeout(HOLD, rx).await {
            Ok(r) => answer(r),
            Err(_) => ReplyAnswer { again: true, ..Default::default() },
        }
    }

    /// Wait for whatever the user writes to `session`.
    pub async fn listen(&self, session: &str, warms: bool) -> ReplyAnswer {
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.state.lock().unwrap();
            st.listening.insert(session.to_string(), tx);
            if warms { st.warmers.insert(session.to_string()) } else { st.warmers.remove(session) };
        }
        match timeout(HOLD, rx).await {
            Ok(r) => answer(r),
            Err(_) => ReplyAnswer { again: true, ..Default::default() },
        }
    }

    /// Whether what the user writes now would reach `session`.
    pub fn can_reach(&self, session: &str) -> bool {
        let st = self.state.lock().unwrap();
        [&st.listening, &st.waiting].iter().any(|lines| lines.get(session).is_some_and(|tx| !tx.is_closed()))
    }

    /// Hand `reply` to `session` in answer to its alert. An error means it was NOT delivered.
    pub async fn send(&self, session: &str, reply: Reply) -> Result<(), &'static str> {
        self.deliver(reply, |st| st.waiting.remove(session)).await
    }

    /// Hand `reply` to `session`, whatever it is doing. An error means it was NOT delivered.
    pub async fn write(&self, session: &str, reply: Reply) -> Result<(), &'static str> {
        self.deliver(reply, |st| {
            st.listening.remove(session).filter(|tx| !tx.is_closed()).or_else(|| st.waiting.remove(session))
        }).await
    }

    /// Ask `session` to close. False when it isn't listening.
    pub fn end(&self, session: &str) -> bool {
        let line = self.state.lock().unwrap().listening.remove(session);
        line.is_some_and(|tx| tx.send(Reply { end: true, ..Default::default() }).is_ok())
    }

    pub fn can_warm(&self, session: &str) -> bool {
        self.state.lock().unwrap().warmers.contains(session)
    }

    /// Ask `session` to use its cache. False when it isn't listening.
    pub fn warm(&self, session: &str) -> bool {
        let line = {
            let mut st = self.state.lock().unwrap();
            if !st.warmers.contains(session) {
                return false;
            }
            st.listening.remove(session)
        };
        line.is_some_and(|tx| tx.send(Reply { warm: true, ..Default::default() }).is_ok())
    }

    async fn deliver(
        &self, mut reply: Reply, line: impl Fn(&mut State) -> Option<oneshot::Sender<Reply>>,
    ) -> Result<(), &'static str> {
        let deadline = Instant::now() + FIND_SESSION;
        loop {
            let open = line(&mut self.state.lock().unwrap());
            if let Some(tx) = open {
                match tx.send(reply) {
                    Ok(()) => return Ok(()),
                    Err(back) => reply = back, // that wait is gone; a new one may be on its way
                }
            }
            if Instant::now() >= deadline {
                return Err("Couldn't reach that session. Is it still open?");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

fn answer(reply: Result<Reply, oneshot::error::RecvError>) -> ReplyAnswer {
    match reply {
        Ok(Reply { end: true, .. }) => ReplyAnswer { end: true, ..Default::default() },
        Ok(Reply { warm: true, .. }) => ReplyAnswer { warm: true, ..Default::default() },
        Ok(Reply { text, pictures, .. }) => ReplyAnswer { reply: Some(text), pictures, ..Default::default() },
        Err(_) => ReplyAnswer::default(),
    }
}

pub struct OpenAlert {
    desk: Arc<ReplyDesk>,
    session: String,
}

impl Drop for OpenAlert {
    fn drop(&mut self) {
        let mut st = self.desk.state.lock().unwrap();
        if let Some(n) = st.alerts.get_mut(&self.session) {
            *n -= 1;
            if *n == 0 {
                st.alerts.remove(&self.session);
                st.waiting.remove(&self.session); // ends the wait with "no reply"
                st.guesses.remove(&self.session);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_session_that_can_is_asked_to_keep_its_cache_warm() {
        let desk = Arc::new(ReplyDesk::default());
        for (warms, expected) in [(false, false), (true, true)] {
            let line = tokio::spawn({
                let desk = desk.clone();
                async move { desk.listen("a", warms).await }
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!((desk.can_warm("a"), desk.warm("a")), (expected, expected));
            if expected {
                assert_eq!(line.await.unwrap(), ReplyAnswer { warm: true, ..Default::default() });
                assert!(!desk.warm("a")); // until it listens again
            } else {
                line.abort();
            }
        }
    }

    #[test]
    fn a_guess_lasts_as_long_as_its_alert() {
        let desk = Arc::new(ReplyDesk::default());
        assert!(!desk.guess("a", "too late".into()));
        let alert = desk.alert("a");
        assert_eq!(desk.guessed("a"), None);
        assert!(desk.guess("a", "publish it".into()));
        assert_eq!(desk.guessed("a").as_deref(), Some("publish it"));
        assert_eq!(desk.guessed("b"), None);
        drop(alert);
        assert_eq!(desk.guessed("a"), None);
    }

    fn text(text: &str) -> Reply {
        Reply { text: text.into(), ..Default::default() }
    }

    fn wait_for(desk: &Arc<ReplyDesk>, session: &'static str) -> tokio::task::JoinHandle<ReplyAnswer> {
        let desk = desk.clone();
        tokio::spawn(async move { desk.wait(session).await })
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_reaches_only_the_session_it_was_typed_for() {
        let desk = Arc::new(ReplyDesk::default());
        let _a = desk.alert("a");
        let b = desk.alert("b");
        let (to_a, to_b) = (wait_for(&desk, "a"), wait_for(&desk, "b"));
        tokio::time::sleep(Duration::from_secs(60)).await;
        desk.send("a", Reply { text: "yes".into(), pictures: vec!["cat.png".into()], ..Default::default() }).await.unwrap();
        let answer = to_a.await.unwrap();
        assert_eq!((answer.reply.as_deref(), answer.pictures), (Some("yes"), vec!["cat.png".to_string()]));
        assert!(!to_b.is_finished());
        drop(b); // dismissed
        assert_eq!(to_b.await.unwrap(), ReplyAnswer::default());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_sent_before_the_session_connects_still_arrives() {
        let desk = Arc::new(ReplyDesk::default());
        let _open = desk.alert("a");
        let desk2 = desk.clone();
        let sent = tokio::spawn(async move { desk2.send("a", text("go")).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(desk.wait("a").await.reply.as_deref(), Some("go"));
        assert!(sent.await.unwrap().is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_closed_is_reported_not_swallowed() {
        let desk = Arc::new(ReplyDesk::default());
        let _open = desk.alert("a");
        let wait = wait_for(&desk, "a");
        tokio::time::sleep(Duration::from_secs(1)).await;
        wait.abort(); // the terminal was closed
        let _ = wait.await;
        assert!(desk.send("a", text("hello?")).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn the_user_can_write_to_a_session_that_has_no_alert() {
        let desk = Arc::new(ReplyDesk::default());
        assert!(!desk.can_reach("a"));
        let listen = |desk: &Arc<ReplyDesk>| {
            let desk = desk.clone();
            tokio::spawn(async move { desk.listen("a", false).await })
        };
        let line = listen(&desk);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(desk.can_reach("a") && !desk.can_reach("b"));
        desk.write("a", text("also this")).await.unwrap();
        assert_eq!(line.await.unwrap().reply.as_deref(), Some("also this"));
        // A second message waits for the session to pick the line up again.
        let desk2 = desk.clone();
        let second = tokio::spawn(async move { desk2.write("a", text("and this")).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(desk.listen("a", false).await.reply.as_deref(), Some("and this"));
        assert!(second.await.unwrap().is_ok());

        let line = listen(&desk);
        tokio::time::sleep(Duration::from_secs(1)).await;
        line.abort();
        let _ = line.await;
        assert!(!desk.can_reach("a") && desk.write("a", text("hello?")).await.is_err());
        // Asked to close, it hears that instead of a message.
        let line = listen(&desk);
        while !desk.end("a") {
            tokio::task::yield_now().await;
        }
        let last = line.await.unwrap();
        assert_eq!((last.end, last.reply), (true, None));
        assert!(!desk.end("a"));
        // One with an older add-on listens only when it is done.
        let _open = desk.alert("a");
        let wait = wait_for(&desk, "a");
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(desk.can_reach("a"));
        desk.write("a", text("go")).await.unwrap();
        assert_eq!(wait.await.unwrap().reply.as_deref(), Some("go"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_suppressed_alert_releases_the_session_and_a_long_one_asks_it_back() {
        let desk = Arc::new(ReplyDesk::default());
        assert_eq!(desk.wait("a").await, ReplyAnswer::default());
        let _open = desk.alert("a");
        assert!(desk.wait("a").await.again);
        let second = wait_for(&desk, "a");
        tokio::time::sleep(Duration::from_secs(1)).await;
        desk.send("a", text("late")).await.unwrap();
        assert_eq!(second.await.unwrap().reply.as_deref(), Some("late"));
    }
}
