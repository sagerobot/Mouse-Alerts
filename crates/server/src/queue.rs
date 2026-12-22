//! Decides which alert gets the single box next.
//!
//! - Approvals and questions block an agent, so they go ahead of "waiting for you" notifications
//!   and take the box over from one that is already up.
//! - A source (an agent session, or a project when the session is unknown) has at most one
//!   notification waiting or showing: ten finished turns are one piece of news, not ten boxes.
//! - The one the user picks in the dock ([`AlertQueue::prefer`]) goes before everything, and keeps the
//!   box until it is dealt with.
//! - Dropping a [`Permit`], or a waiting [`AlertQueue::admit`] future, always frees its place, so
//!   an agent that gives up can never block the alerts behind it.

use protocol::RequestKind;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// After the user dismisses a source's notification, more from that source stay silent for this
/// long: they already know.
pub const ACKNOWLEDGED_FOR: Duration = Duration::from_secs(10);

struct Ticket {
    id: u64,
    kind: RequestKind,
    source: String,
}

struct Active {
    ticket: Ticket,
    preempt: Arc<Notify>,
    /// The user picked it, so nothing takes the box from it.
    picked: bool,
}

#[derive(Default)]
struct State {
    last_id: u64,
    waiting: Vec<Ticket>,
    active: Option<Active>,
    acknowledged: HashMap<String, Instant>,
    /// The source whose alert the user wants to see now.
    preferred: Option<String>,
}

#[derive(Default)]
pub struct AlertQueue {
    state: Mutex<State>,
    changed: Notify,
}

fn is_notification(kind: RequestKind) -> bool {
    matches!(kind, RequestKind::Notification)
}

impl State {
    /// The one the user picked, else the oldest blocking request, else the oldest notification.
    fn next_id(&self) -> Option<u64> {
        self.waiting
            .iter()
            .find(|t| self.preferred.as_ref() == Some(&t.source))
            .or_else(|| self.waiting.iter().find(|t| !is_notification(t.kind)))
            .or_else(|| self.waiting.first())
            .map(|t| t.id)
    }

    /// Ask whatever is in the box to go back in line, unless that is `source`'s own.
    fn make_way(&self, source: &str) {
        if let Some(active) = self.active.as_ref().filter(|a| a.ticket.source != source) {
            active.preempt.notify_one();
        }
    }
}

impl AlertQueue {
    /// Wait for the box. `None` means this alert is redundant (its source already has a newer
    /// notification, one on screen, or one the user just dismissed) and must not be shown.
    pub async fn admit(self: &Arc<Self>, kind: RequestKind, source: &str) -> Option<Permit> {
        let id = self.enqueue(kind, source)?;
        // Leaves the queue if this future is dropped or the alert turns out redundant.
        let _waiting = Waiting { queue: self, id };
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable(); // registered before the check, so no wake-up is missed
            {
                let mut st = self.state.lock().unwrap();
                let at = st.waiting.iter().position(|t| t.id == id)?;
                if st.active.is_none() && st.next_id() == Some(id) {
                    let ticket = st.waiting.remove(at);
                    let preempt = Arc::new(Notify::new());
                    let picked = st.preferred.take_if(|s| *s == ticket.source).is_some();
                    st.active = Some(Active { ticket, preempt: preempt.clone(), picked });
                    return Some(Permit { queue: self.clone(), id, preempt });
                }
            }
            changed.await;
        }
    }

    fn enqueue(&self, kind: RequestKind, source: &str) -> Option<u64> {
        let mut st = self.state.lock().unwrap();
        st.acknowledged.retain(|_, at| at.elapsed() < ACKNOWLEDGED_FOR);
        let picked = st.preferred.as_deref() == Some(source);
        if picked {
            st.make_way(source);
        }
        if is_notification(kind) {
            let showing = st.active.as_ref().is_some_and(|a| {
                is_notification(a.ticket.kind) && a.ticket.source == source
            });
            if showing || (!picked && st.acknowledged.contains_key(source)) {
                return None;
            }
            st.waiting.retain(|t| !(is_notification(t.kind) && t.source == source));
        } else if let Some(active) = &st.active {
            if is_notification(active.ticket.kind) && !active.picked {
                active.preempt.notify_one();
            }
        }
        st.last_id += 1;
        let id = st.last_id;
        st.waiting.push(Ticket { id, kind, source: source.to_string() });
        drop(st);
        self.changed.notify_waiters();
        Some(id)
    }

    /// The user wants to see `source`'s alert: it is next, now or as soon as it gets in line.
    pub fn prefer(&self, source: &str) {
        let mut st = self.state.lock().unwrap();
        st.preferred = Some(source.to_string());
        if st.waiting.iter().any(|t| t.source == source) {
            st.make_way(source);
        }
        drop(st);
        self.changed.notify_waiters();
    }

    pub fn is_waiting(&self, source: &str) -> bool {
        self.state.lock().unwrap().waiting.iter().any(|t| t.source == source)
    }

    /// The user dismissed `source`'s notification.
    pub fn acknowledge(&self, source: &str) {
        self.state.lock().unwrap().acknowledged.insert(source.to_string(), Instant::now());
    }

    /// `source` is working again: drop its waiting notification or question (whose `admit` returns
    /// `None`), and let its next one through even if the user dismissed the last a moment ago.
    pub fn resumed(&self, source: &str) {
        let mut st = self.state.lock().unwrap();
        st.waiting.retain(|t| t.kind == RequestKind::Approval || t.source != source);
        st.acknowledged.remove(source);
        drop(st);
        self.changed.notify_waiters();
    }
}

impl AlertQueue {
    /// What `source` asked was answered somewhere else: drop it, if it is still in line.
    pub fn answered(&self, source: &str) {
        self.state.lock().unwrap().waiting.retain(|t| is_notification(t.kind) || t.source != source);
        self.changed.notify_waiters();
    }
}

struct Waiting<'a> {
    queue: &'a AlertQueue,
    id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.queue.state.lock().unwrap().waiting.retain(|t| t.id != self.id);
        self.queue.changed.notify_waiters();
    }
}

/// The right to use the box. Dropping it hands the box to the next alert.
pub struct Permit {
    queue: Arc<AlertQueue>,
    id: u64,
    preempt: Arc<Notify>,
}

impl Permit {
    /// Unique per admission, never 0. Clicks carry it so they can only answer their own alert.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Resolves when a blocking request needs the box this notification is occupying.
    pub async fn preempted(&self) {
        self.preempt.notified().await;
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut st = self.queue.state.lock().unwrap();
        if st.active.as_ref().is_some_and(|a| a.ticket.id == self.id) {
            st.active = None;
        }
        drop(st);
        self.queue.changed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::timeout;
    use RequestKind::{Approval, Notification, Question};

    const SOON: Duration = Duration::from_millis(200);

    fn queue() -> Arc<AlertQueue> {
        Arc::new(AlertQueue::default())
    }

    /// Start waiting in the background and let the task reach the queue.
    async fn wait_in_line(
        q: &Arc<AlertQueue>, kind: RequestKind, project: &'static str,
    ) -> tokio::task::JoinHandle<Option<Permit>> {
        let q2 = q.clone();
        let handle = tokio::spawn(async move { q2.admit(kind, project).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        handle
    }

    #[tokio::test]
    async fn one_box_at_a_time() {
        let q = queue();
        let first = q.admit(Approval, "a").await.unwrap();
        let second = wait_in_line(&q, Approval, "a").await;
        assert!(!second.is_finished());
        let first_id = first.id();
        drop(first);
        let second = timeout(SOON, second).await.unwrap().unwrap().unwrap();
        assert_ne!(second.id(), first_id);
    }

    #[tokio::test]
    async fn a_burst_from_one_project_leaves_one_notification() {
        let q = queue();
        let busy = q.admit(Approval, "x").await.unwrap();
        let mut burst = Vec::new();
        for _ in 0..5 {
            burst.push(wait_in_line(&q, Notification, "bot").await);
        }
        let other = wait_in_line(&q, Notification, "other").await;
        drop(busy);
        let mut shown = 0;
        for h in burst {
            if timeout(SOON, h).await.unwrap().unwrap().is_some() {
                shown += 1; // the permit drops here, freeing the box
            }
        }
        assert_eq!(shown, 1);
        assert!(timeout(SOON, other).await.unwrap().unwrap().is_some());
    }

    #[tokio::test]
    async fn repeats_are_redundant_while_showing_and_just_after_dismissal() {
        let q = queue();
        let up = q.admit(Notification, "bot").await.unwrap();
        assert!(q.admit(Notification, "bot").await.is_none());
        q.acknowledge("bot");
        drop(up);
        assert!(q.admit(Notification, "bot").await.is_none());
        assert!(q.admit(Notification, "other").await.is_some());
        assert!(q.admit(Approval, "bot").await.is_some()); // approvals are never swallowed
    }

    #[tokio::test]
    async fn an_approval_takes_the_box_from_a_notification() {
        let q = queue();
        let note = q.admit(Notification, "a").await.unwrap();
        let waiting_note = wait_in_line(&q, Notification, "b").await;
        let approval = wait_in_line(&q, Approval, "c").await;
        timeout(SOON, note.preempted()).await.expect("notification should yield");
        drop(note);
        let approval = timeout(SOON, approval).await.unwrap().unwrap().unwrap();
        assert!(!waiting_note.is_finished()); // still behind the approval
        drop(approval);
        assert!(timeout(SOON, waiting_note).await.unwrap().unwrap().is_some());
    }

    #[tokio::test]
    async fn the_alert_the_user_picks_comes_first_and_stays() {
        let q = queue();
        let approval = q.admit(Approval, "a").await.unwrap();
        q.acknowledge("done"); // closed a moment ago, and now wanted back
        q.prefer("done");
        let done = wait_in_line(&q, Notification, "done").await;
        timeout(SOON, approval.preempted()).await.expect("the pick takes the box, even from an approval");
        drop(approval);
        let done = timeout(SOON, done).await.unwrap().unwrap().unwrap();
        let _back = wait_in_line(&q, Approval, "a").await;
        assert!(timeout(Duration::from_millis(50), done.preempted()).await.is_err());

        let _b = wait_in_line(&q, Approval, "b").await;
        let c = wait_in_line(&q, Approval, "c").await;
        q.prefer("c");
        timeout(SOON, done.preempted()).await.expect("another pick does take it");
        drop(done);
        assert!(timeout(SOON, c).await.unwrap().unwrap().is_some());
    }

    #[tokio::test]
    async fn an_approval_answered_in_the_terminal_leaves_the_line() {
        let q = queue();
        let _busy = q.admit(Approval, "x").await.unwrap();
        let answered = wait_in_line(&q, Approval, "a").await;
        let other = wait_in_line(&q, Approval, "b").await;
        q.answered("a");
        assert!(timeout(SOON, answered).await.unwrap().unwrap().is_none());
        assert!(!other.is_finished());
    }

    #[tokio::test]
    async fn an_approval_is_not_preempted_by_another() {
        let q = queue();
        let first = q.admit(Approval, "a").await.unwrap();
        let _second = wait_in_line(&q, Approval, "b").await;
        assert!(timeout(Duration::from_millis(50), first.preempted()).await.is_err());
    }

    #[tokio::test]
    async fn answering_in_the_terminal_withdraws_what_it_answered() {
        let q = queue();
        let busy = q.admit(Approval, "x").await.unwrap();
        let stale = wait_in_line(&q, Notification, "a").await;
        let approval = wait_in_line(&q, Approval, "a").await;
        let answered = wait_in_line(&q, Question, "a").await;
        let other = wait_in_line(&q, Notification, "b").await;
        q.resumed("a");
        assert!(timeout(SOON, stale).await.unwrap().unwrap().is_none());
        assert!(timeout(SOON, answered).await.unwrap().unwrap().is_none());
        drop(busy);
        assert!(timeout(SOON, approval).await.unwrap().unwrap().is_some());
        assert!(timeout(SOON, other).await.unwrap().unwrap().is_some());
    }

    #[tokio::test]
    async fn a_quick_turn_after_a_dismissal_still_alerts() {
        let q = queue();
        q.acknowledge("a");
        assert!(q.admit(Notification, "a").await.is_none());
        q.resumed("a");
        assert!(q.admit(Notification, "a").await.is_some());
    }

    #[tokio::test]
    async fn an_agent_that_gives_up_frees_its_place() {
        let q = queue();
        let first = q.admit(Approval, "a").await.unwrap();
        let gone = wait_in_line(&q, Approval, "gone").await;
        let next = wait_in_line(&q, Approval, "next").await;
        gone.abort();
        let _ = gone.await;
        drop(first);
        assert!(timeout(SOON, next).await.unwrap().unwrap().is_some());
    }
}
