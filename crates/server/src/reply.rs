//! Carries what the user types in the box back to the Claude Code session that asked.
//!
//! Two connections meet here, matched by session id: the alert (from the Stop hook, which never
//! waits) and the wait for a reply (from our Claude Code mod, which arrives a moment later and
//! holds on until the alert ends).

use protocol::ReplyAnswer;
use std::collections::HashMap;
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
    waiting: HashMap<String, oneshot::Sender<String>>,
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

    /// Wait for the user's reply to `session`'s alert.
    pub async fn wait(&self, session: &str) -> ReplyAnswer {
        let (tx, mut rx) = oneshot::channel();
        // Dropping an earlier sender ends that wait: only a session's newest one counts.
        self.state.lock().unwrap().waiting.insert(session.to_string(), tx);
        let answer = |r: Result<String, _>| ReplyAnswer { reply: r.ok(), again: false };
        if let Ok(r) = timeout(GRACE, &mut rx).await {
            return answer(r);
        }
        if !self.state.lock().unwrap().alerts.contains_key(session) {
            return ReplyAnswer::default();
        }
        match timeout(HOLD, rx).await {
            Ok(r) => answer(r),
            Err(_) => ReplyAnswer { reply: None, again: true },
        }
    }

    /// Hand `text` to `session`. An error means it was NOT delivered.
    pub async fn send(&self, session: &str, mut text: String) -> Result<(), &'static str> {
        let deadline = Instant::now() + FIND_SESSION;
        loop {
            let waiting = self.state.lock().unwrap().waiting.remove(session);
            if let Some(tx) = waiting {
                match tx.send(text) {
                    Ok(()) => return Ok(()),
                    Err(back) => text = back, // that wait is gone; a new one may be on its way
                }
            }
            if Instant::now() >= deadline {
                return Err("Couldn't reach Claude. Is that session still open?");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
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
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        desk.send("a", "yes".into()).await.unwrap();
        assert_eq!(to_a.await.unwrap().reply.as_deref(), Some("yes"));
        assert!(!to_b.is_finished());
        drop(b); // dismissed
        assert_eq!(to_b.await.unwrap(), ReplyAnswer::default());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_sent_before_the_session_connects_still_arrives() {
        let desk = Arc::new(ReplyDesk::default());
        let _open = desk.alert("a");
        let desk2 = desk.clone();
        let sent = tokio::spawn(async move { desk2.send("a", "go".into()).await });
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
        assert!(desk.send("a", "hello?".into()).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_suppressed_alert_releases_the_session_and_a_long_one_asks_it_back() {
        let desk = Arc::new(ReplyDesk::default());
        assert_eq!(desk.wait("a").await, ReplyAnswer::default());
        let _open = desk.alert("a");
        assert!(desk.wait("a").await.again);
        let second = wait_for(&desk, "a");
        tokio::time::sleep(Duration::from_secs(1)).await;
        desk.send("a", "late".into()).await.unwrap();
        assert_eq!(second.await.unwrap().reply.as_deref(), Some("late"));
    }
}
