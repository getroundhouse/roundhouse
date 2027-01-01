use std::sync::Arc;

use protocol::client::reader::{Body, Item};
use protocol::client::window::{SentPrompt, Waiting};
use protocol::model::Seq;

use super::TranscriptLog;

impl TranscriptLog {
    /// Includes prompts outside the window, since the first one can hold up a visible one.
    pub fn sent_prompts(&self) -> &[SentPrompt] {
        self.waiting.as_ref().map_or(&[], |waiting| &waiting.sent)
    }

    /// Requests with no answer yet, oldest first, whether or not their rows are loaded.
    pub fn open_requests(&self) -> Vec<&Item> {
        if let Some(waiting) = &self.waiting {
            return waiting.requests.iter().collect();
        }
        // Goes at client protocol 8. A hub that doesn't say what waits still says which loaded requests were answered.
        let open = |item: &&Item| matches!(item.body, Body::ApprovalRequested { .. }) && item.approval.is_none();
        self.items().iter().map(Arc::as_ref).filter(open).collect()
    }

    /// The failed request Retry sends again. A prompt on its way from here takes it away before the hub records that
    /// prompt, so a second press can't send it twice.
    pub fn failed_request(&self) -> Option<Seq> {
        self.waiting.as_ref()?.retry.filter(|_| self.pending.is_empty())
    }

    /// The end of the turn that `request` failed, if it's loaded.
    pub fn failed_reply(&self, request: Seq) -> Option<Seq> {
        let ended = |item: &&Arc<Item>| matches!(item.body, Body::TurnEnded { .. }) && item.order.id.seq > request;
        self.items().iter().find(ended).map(|item| item.order.id.seq)
    }

    pub(super) fn waits_for(&mut self, waiting: Waiting) {
        self.waiting = Some(Arc::new(waiting));
        self.changes.waiting = true;
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::reader::{Approval, Document, ItemId};
    use protocol::client::window::{Change, Delta, Window};
    use protocol::event::{EventBody, NoticeLevel, TurnOutcome};
    use protocol::fixtures::{approval_request, event, request_failed, to_run, turn_ended};
    use protocol::model::{Place, QueuedPrompt};
    use protocol::prompt::{Prompt, PromptFrom};

    use super::super::fixtures::recorded;
    use super::*;

    const LAST: Seq = Seq::new(600);

    fn asked(seq: u64) -> Item {
        recorded(&event(Seq::new(seq), approval_request(&seq.to_string(), to_run("ls")).into()), 0).unwrap()
    }

    fn notice() -> Item {
        let body = EventBody::Notice { level: NoticeLevel::Info, message: "later".into(), subagent: None };
        recorded(&event(LAST, body), 0).unwrap()
    }

    fn deliver(log: &mut TranscriptLog, change: Change, waiting: Option<Waiting>) {
        let (through, last, window) = (LAST, Place::new(LAST.get()), Window::LATEST);
        let delta = Delta { window, generation: 0, through, last, earlier: true, later: false, change, waiting };
        log.deliver(&Document { chat: "s".into(), child: None }, delta).unwrap();
    }

    fn rows(newest: Vec<Item>) -> Change {
        Change::Replace { newest, complete: true, writing: None, groups: Vec::new() }
    }

    fn open(log: &TranscriptLog) -> Vec<u64> {
        log.open_requests().iter().map(|item| item.order.id.seq.get()).collect()
    }

    #[test]
    fn a_request_far_outside_the_window_waits_until_the_hub_says_otherwise() {
        let mut log = TranscriptLog::default();
        let requests =
            |seqs: &[u64]| Waiting { requests: seqs.iter().copied().map(asked).collect(), ..Waiting::default() };
        deliver(&mut log, rows(vec![notice()]), Some(requests(&[9, 12])));
        assert_eq!(open(&log), [9, 12]);
        log.take_changes();

        deliver(&mut log, rows(vec![notice()]), None);
        assert_eq!(open(&log), [9, 12], "nothing said is nothing new");
        assert!(!log.take_changes().waiting);

        deliver(&mut log, Change::Covered, Some(requests(&[12])));
        assert_eq!(open(&log), [12]);
        let changes = log.take_changes();
        assert!(changes.waiting && changes.rows.is_none(), "though no row changed");
    }

    #[test]
    fn a_hub_that_doesnt_say_what_waits_leaves_it_to_the_loaded_requests() {
        let source = ItemId { seq: LAST, member: 0 };
        let mut answered = asked(9);
        answered.approval = Some(Box::new(Approval { source, decision: None, by_setting: false }));
        let mut log = TranscriptLog::default();

        deliver(&mut log, rows(vec![answered, asked(12), notice()]), None);

        assert_eq!(open(&log), [12]);
        assert!(log.take_changes().waiting);
        assert_eq!(log.failed_request(), None);
    }

    #[test]
    fn a_failed_request_is_named_by_the_end_of_the_turn_it_failed() {
        let item = |seq, body| recorded(&event(Seq::new(seq), body), 0).unwrap();
        let earlier = item(5, turn_ended(TurnOutcome::Success));
        let failed = item(9, request_failed("refused", None));
        let mut log = TranscriptLog::default();

        deliver(&mut log, rows(vec![earlier.clone(), failed.clone()]), None);
        assert_eq!(log.failed_reply(Seq::new(9)), None, "its end isn't loaded");

        let ended = item(10, turn_ended(TurnOutcome::Error));
        deliver(&mut log, rows(vec![earlier, failed, ended]), None);
        assert_eq!(log.failed_reply(Seq::new(9)), Some(Seq::new(10)));
    }

    #[test]
    fn retry_goes_as_a_prompt_is_sent_and_comes_back_if_it_couldnt_be() {
        let mut log = TranscriptLog::default();
        let failed = Waiting { retry: Some(Seq::new(9)), ..Waiting::default() };
        deliver(&mut log, rows(vec![notice()]), Some(failed));
        assert_eq!(log.failed_request(), Some(Seq::new(9)), "though it isn't loaded");

        log.add_pending(QueuedPrompt {
            client_msg_id: "m".into(),
            revision: 0,
            prompt: Prompt::new("Continue"),
            from: PromptFrom::Person,
            compaction: None,
        });
        assert_eq!(log.failed_request(), None);
        log.remove_pending(&"m".into());
        assert_eq!(log.failed_request(), Some(Seq::new(9)));

        deliver(&mut log, Change::Covered, Some(Waiting::default()));
        assert_eq!(log.failed_request(), None);
    }
}
