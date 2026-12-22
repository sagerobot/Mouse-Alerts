//! Decides which alert gets the single box next.
//!
//! - Approvals and questions block an agent, so they go ahead of "waiting for you" notifications
//!   and take the box over from one that is already up.
//! - A project has at most one notification waiting or showing: ten finished turns are one piece
//!   of news, not ten boxes to click through.
//! - Dropping a [`Permit`], or a waiting [`AlertQueue::admit`] future, always frees its place, so
//!   an agent that gives up can never block the alerts behind it.

use protocol::RequestKind;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// After the user dismisses a project's notification, more from that project stay silent for this
/// long: they already know.
pub const ACKNOWLEDGED_FOR: Duration = Duration::from_secs(10);

struct Ticket {
    id: u64,
    kind: RequestKind,
    project: String,
}

struct Active {
    ticket: Ticket,
    preempt: Arc<Notify>,
}

#[derive(Default)]
struct State {
    last_id: u64,
    waiting: Vec<Ticket>,
    active: Option<Active>,
    acknowledged: HashMap<String, Instant>,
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
    /// Oldest blocking request, else oldest notification.
    fn next_id(&self) -> Option<u64> {
        self.waiting
            .iter()
            .find(|t| !is_notification(t.kind))
            .or_else(|| self.waiting.first())
            .map(|t| t.id)
    }
}

impl AlertQueue {
    /// Wait for the box. `None` means this alert is redundant (its project already has a newer
    /// notification, one on screen, or one the user just dismissed) and must not be shown.
    pub async fn admit(self: &Arc<Self>, kind: RequestKind, project: &str) -> Option<Permit> {
        let id = self.enqueue(kind, project)?;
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
                    st.active = Some(Active { ticket, preempt: preempt.clone() });
                    return Some(Permit { queue: self.clone(), id, preempt });
                }
            }
            changed.await;
        }
    }

    fn enqueue(&self, kind: RequestKind, project: &str) -> Option<u64> {
        let mut st = self.state.lock().unwrap();
        st.acknowledged.retain(|_, at| at.elapsed() < ACKNOWLEDGED_FOR);
        if is_notification(kind) {
            let showing = st.active.as_ref().is_some_and(|a| {
                is_notification(a.ticket.kind) && a.ticket.project == project
            });
            if showing || st.acknowledged.contains_key(project) {
                return None;
            }
            st.waiting.retain(|t| !(is_notification(t.kind) && t.project == project));
        } else if let Some(active) = &st.active {
            if is_notification(active.ticket.kind) {
                active.preempt.notify_one();
            }
        }
        st.last_id += 1;
        let id = st.last_id;
        st.waiting.push(Ticket { id, kind, project: project.to_string() });
        drop(st);
        self.changed.notify_waiters();
        Some(id)
    }

    /// The user dismissed `project`'s notification.
    pub fn acknowledge(&self, project: &str) {
        self.state.lock().unwrap().acknowledged.insert(project.to_string(), Instant::now());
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
    use RequestKind::{Approval, Notification};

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
    async fn an_approval_is_not_preempted_by_another() {
        let q = queue();
        let first = q.admit(Approval, "a").await.unwrap();
        let _second = wait_in_line(&q, Approval, "b").await;
        assert!(timeout(Duration::from_millis(50), first.preempted()).await.is_err());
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
