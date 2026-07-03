//! Per-project cache of the latest turn: last message (rule matching), recent exchanges
//! (AI context), the generated suggestions, and the in-flight generation's abort handle.
//! Replaces the old daemon-wide `last_message` cache (the multi-session quick-reply bug).
//! Recency = the global turn counter, so behavior is deterministic (no clocks).

use std::collections::HashMap;
use tokio::task::AbortHandle;

pub const MAX_PROJECTS: usize = 8;

pub struct TurnEntry {
    pub last_message: String,
    pub recent_messages: Vec<protocol::RecentMessage>,
    /// The turn id this entry was written at; store_ai/set_abort with any other id are stale.
    pub turn: u64,
    /// None = not generated (yet / failed / disabled). Some = ready to show.
    pub ai_replies: Option<Vec<String>>,
    /// One-line AI summary of this turn's last message, for the Notification box.
    /// None = not generated (yet / failed / disabled / model omitted it).
    pub ai_summary: Option<String>,
    /// In-flight generation for this turn, aborted when a new turn supersedes it.
    pub abort: Option<AbortHandle>,
}

#[derive(Default)]
pub struct TurnStore {
    entries: HashMap<String, TurnEntry>,
    next_turn: u64,
}

impl TurnStore {
    /// A new Stop arrived for `project`: bump the counter, clear stale AI replies, abort any
    /// in-flight generation, and evict the least-recent project beyond capacity.
    pub fn record_turn(&mut self, project: &str, last_message: String, recent: Vec<protocol::RecentMessage>) -> u64 {
        self.next_turn += 1;
        let turn = self.next_turn;
        if let Some(e) = self.entries.get_mut(project) {
            if let Some(h) = e.abort.take() { h.abort(); }
            e.last_message = last_message;
            e.recent_messages = recent;
            e.turn = turn;
            e.ai_replies = None;
            e.ai_summary = None;
        } else {
            self.entries.insert(project.to_string(), TurnEntry {
                last_message, recent_messages: recent, turn, ai_replies: None, ai_summary: None, abort: None,
            });
            if self.entries.len() > MAX_PROJECTS {
                if let Some(oldest) = self.entries.iter().min_by_key(|(_, e)| e.turn).map(|(k, _)| k.clone()) {
                    if let Some(mut e) = self.entries.remove(&oldest) {
                        if let Some(h) = e.abort.take() { h.abort(); }
                    }
                }
            }
        }
        turn
    }

    /// Attach the spawned generation's abort handle — only if `turn` is still current.
    pub fn set_abort(&mut self, project: &str, turn: u64, handle: AbortHandle) {
        if let Some(e) = self.entries.get_mut(project) {
            if e.turn == turn { e.abort = Some(handle); }
        }
    }

    /// Store generation output; false (dropped) if the turn was superseded meanwhile.
    pub fn store_ai(&mut self, project: &str, turn: u64, replies: Vec<String>, summary: Option<String>) -> bool {
        match self.entries.get_mut(project) {
            Some(e) if e.turn == turn => {
                e.ai_replies = Some(replies);
                e.ai_summary = summary;
                e.abort = None;
                true
            }
            _ => false,
        }
    }

    pub fn get(&self, project: &str) -> Option<&TurnEntry> {
        self.entries.get(project)
    }

    /// If `project`'s current turn still needs an AI (re)generation — it has exchanges for
    /// context, no replies, and no generation actually running — return what a spawn needs:
    /// (turn id, exchanges, last message). A *failed* generation leaves its finished
    /// AbortHandle behind (`store_ai` only clears it on success), so "running" must be
    /// `is_finished()`, not `abort.is_some()` — otherwise one failure blocks retries forever.
    pub fn ai_retry_context(&self, project: &str) -> Option<(u64, Vec<protocol::RecentMessage>, String)> {
        let e = self.entries.get(project)?;
        let in_flight = e.abort.as_ref().is_some_and(|h| !h.is_finished());
        if e.recent_messages.is_empty() || e.ai_replies.is_some() || in_flight {
            return None;
        }
        Some((e.turn, e.recent_messages.clone(), e.last_message.clone()))
    }

    /// Which project's cache should the palette serve? Unique window-title match wins;
    /// otherwise the most recently updated project (exactly the old daemon-wide behavior).
    pub fn resolve_project(&self, title: Option<&str>) -> Option<String> {
        if let Some(t) = title {
            let names: Vec<String> = self.entries.keys().cloned().collect();
            if let Some(p) = foreground::match_project_by_title(t, &names) {
                return Some(p);
            }
        }
        self.entries.iter().max_by_key(|(_, e)| e.turn).map(|(k, _)| k.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rm(text: &str) -> Vec<protocol::RecentMessage> {
        vec![protocol::RecentMessage { role: "assistant".into(), text: text.into() }]
    }

    #[test]
    fn record_turn_bumps_and_isolates_projects() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "msg a".into(), rm("a"));
        let t2 = s.record_turn("B", "msg b".into(), rm("b"));
        assert!(t2 > t1);
        assert_eq!(s.get("A").unwrap().last_message, "msg a");
        assert_eq!(s.get("B").unwrap().last_message, "msg b");
    }

    #[test]
    fn store_ai_rejects_stale_turns_and_new_turn_clears_replies() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        assert!(s.store_ai("A", t1, vec!["r1".into()], None));
        assert_eq!(s.get("A").unwrap().ai_replies.as_deref(), Some(&["r1".to_string()][..]));

        let t2 = s.record_turn("A", "two".into(), rm("2"));
        assert!(s.get("A").unwrap().ai_replies.is_none()); // cleared by the new turn
        assert!(!s.store_ai("A", t1, vec!["stale".into()], None)); // old turn rejected
        assert!(s.get("A").unwrap().ai_replies.is_none());
        assert!(s.store_ai("A", t2, vec!["fresh".into()], None));
        assert!(!s.store_ai("unknown", t2, vec!["x".into()], None));
    }

    #[test]
    fn evicts_oldest_project_beyond_capacity() {
        let mut s = TurnStore::default();
        for i in 0..(MAX_PROJECTS + 1) {
            s.record_turn(&format!("p{i}"), "m".into(), rm("m"));
        }
        assert!(s.get("p0").is_none()); // oldest evicted
        assert!(s.get(&format!("p{MAX_PROJECTS}")).is_some());
    }

    #[test]
    fn resolve_project_prefers_unique_title_match_else_most_recent() {
        let mut s = TurnStore::default();
        s.record_turn("alpha", "m".into(), rm("m"));
        s.record_turn("beta", "m".into(), rm("m"));
        assert_eq!(s.resolve_project(Some("src/x.rs - alpha - Visual Studio Code")), Some("alpha".into()));
        // No/ambiguous title -> most recently updated (beta).
        assert_eq!(s.resolve_project(Some("unrelated")), Some("beta".into()));
        assert_eq!(s.resolve_project(None), Some("beta".into()));
        // A fresh turn on alpha makes IT most recent.
        s.record_turn("alpha", "m2".into(), rm("m2"));
        assert_eq!(s.resolve_project(None), Some("alpha".into()));
        assert_eq!(TurnStore::default().resolve_project(None), None);
    }

    #[test]
    fn ai_retry_context_none_without_entry_or_context() {
        let mut s = TurnStore::default();
        assert!(s.ai_retry_context("missing").is_none());
        s.record_turn("A", "msg".into(), vec![]); // no exchanges -> AI has no context
        assert!(s.ai_retry_context("A").is_none());
    }

    #[test]
    fn ai_retry_context_none_when_replies_present() {
        let mut s = TurnStore::default();
        let t = s.record_turn("A", "msg".into(), rm("m"));
        assert!(s.store_ai("A", t, vec!["r".into()], None));
        assert!(s.ai_retry_context("A").is_none());
    }

    #[test]
    fn store_ai_keeps_the_summary_and_new_turn_clears_it() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        assert!(s.store_ai("A", t1, vec!["r".into()], Some("did the thing".into())));
        assert_eq!(s.get("A").unwrap().ai_summary.as_deref(), Some("did the thing"));

        let t2 = s.record_turn("A", "two".into(), rm("2"));
        assert!(s.get("A").unwrap().ai_summary.is_none()); // cleared by the new turn
        assert!(!s.store_ai("A", t1, vec![], Some("stale".into()))); // old turn rejected
        assert!(s.get("A").unwrap().ai_summary.is_none());
        assert!(s.store_ai("A", t2, vec![], None)); // summary-less generation stores fine
        assert!(s.get("A").unwrap().ai_summary.is_none());
    }

    #[test]
    fn ai_retry_context_some_when_never_generated() {
        let mut s = TurnStore::default();
        let t = s.record_turn("A", "msg".into(), rm("m"));
        let (turn, exchanges, last) = s.ai_retry_context("A").unwrap();
        assert_eq!(turn, t);
        assert_eq!(exchanges, rm("m"));
        assert_eq!(last, "msg");
    }

    #[tokio::test]
    async fn ai_retry_context_none_while_generation_in_flight() {
        let mut s = TurnStore::default();
        let t = s.record_turn("A", "msg".into(), rm("m"));
        let task = tokio::spawn(async { tokio::time::sleep(std::time::Duration::from_secs(60)).await; });
        s.set_abort("A", t, task.abort_handle());
        assert!(s.ai_retry_context("A").is_none());
        task.abort();
    }

    #[tokio::test]
    async fn ai_retry_context_some_after_failed_generation() {
        // A failed generation leaves its finished AbortHandle in the entry (store_ai only
        // clears it on success) — the retry gate must see through that stale handle.
        let mut s = TurnStore::default();
        let t = s.record_turn("A", "msg".into(), rm("m"));
        let task = tokio::spawn(async {}); // completes without storing replies, like an Err
        s.set_abort("A", t, task.abort_handle());
        task.await.unwrap();
        let (turn, _, _) = s.ai_retry_context("A").unwrap();
        assert_eq!(turn, t);
    }

    #[tokio::test]
    async fn record_turn_aborts_the_superseded_generation() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        let task = tokio::spawn(async { tokio::time::sleep(std::time::Duration::from_secs(60)).await; });
        s.set_abort("A", t1, task.abort_handle());
        s.record_turn("A", "two".into(), rm("2")); // supersedes -> aborts
        assert!(task.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn set_abort_ignores_stale_turns() {
        let mut s = TurnStore::default();
        let t1 = s.record_turn("A", "one".into(), rm("1"));
        let t2 = s.record_turn("A", "two".into(), rm("2"));
        assert!(t2 > t1);
        let task = tokio::spawn(async {});
        s.set_abort("A", t1, task.abort_handle()); // stale -> dropped
        assert!(s.get("A").unwrap().abort.is_none());
    }
}
