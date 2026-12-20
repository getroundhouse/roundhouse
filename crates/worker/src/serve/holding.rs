//! The prompts an agent was handed and hasn't taken, and the approvals it waits on. Only the worker can tell a prompt
//! the hub never sent from one the agent holds, so it says, as each hub connects.

use std::collections::BTreeSet;

use parking_lot::Mutex;
use protocol::event::EventBody;
use protocol::model::{ApprovalId, Seq};

#[derive(Default)]
pub(crate) struct Holding {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    unread: BTreeSet<Seq>,
    approvals: BTreeSet<ApprovalId>,
}

impl Holding {
    /// Holds what's recorded at `seq` as unread, before the agent is handed it, since the agent can say it took it
    /// before the hub has the reply.
    pub(crate) fn handing(&self, seq: Seq) {
        self.held.lock().unread.insert(seq);
    }

    pub(crate) fn refused(&self, seq: Seq) {
        self.held.lock().unread.remove(&seq);
    }

    pub(crate) fn answered(&self, approval: &ApprovalId) {
        self.held.lock().approvals.remove(approval);
    }

    #[expect(clippy::wildcard_enum_match_arm, reason = "only these events change what's held")]
    pub(crate) fn said(&self, body: &EventBody) {
        let mut held = self.held.lock();
        match body {
            EventBody::PromptTaken { prompt } | EventBody::PromptDropped { prompt } => {
                held.unread.remove(prompt);
            }
            EventBody::ApprovalRequested { approval_id, .. } => {
                held.approvals.insert(approval_id.clone());
            }
            EventBody::ApprovalResolved { approval_id, .. } => {
                held.approvals.remove(approval_id);
            }
            EventBody::AgentExited { .. } => *held = Held::default(),
            _ => {}
        }
    }

    /// Oldest first.
    pub(crate) fn report(&self) -> (Vec<Seq>, Vec<ApprovalId>) {
        let held = self.held.lock();
        (held.unread.iter().copied().collect(), held.approvals.iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::ExitReason;

    use super::*;

    fn exited() -> EventBody {
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: None, signal: None, stderr_tail: vec![] }
    }

    #[test]
    fn what_the_agent_was_handed_is_held_until_it_takes_it_or_drops_it() {
        let holding = Holding::default();
        let (first, second, third) = (Seq::new(3), Seq::new(5), Seq::new(8));
        for seq in [second, first, third] {
            holding.handing(seq);
        }

        holding.said(&EventBody::PromptTaken { prompt: first });
        holding.said(&EventBody::PromptDropped { prompt: third });

        assert_eq!(holding.report().0, [second], "oldest first, and what's left");
    }

    #[test]
    fn what_the_agent_refused_is_not_held() {
        let holding = Holding::default();
        holding.handing(Seq::new(4));

        holding.refused(Seq::new(4));

        assert!(holding.report().0.is_empty());
    }

    #[test]
    fn an_approval_is_waited_on_from_its_request_until_it_is_answered_or_settled() {
        let holding = Holding::default();
        let asking =
            |id: &str| EventBody::from(protocol::fixtures::approval_request(id, protocol::fixtures::to_run("ls")));
        holding.said(&asking("a"));
        holding.said(&asking("b"));
        holding.said(&asking("c"));

        holding.answered(&"a".into());
        holding.said(&EventBody::ApprovalResolved { approval_id: "b".into(), decision: None, by_setting: true });

        assert_eq!(holding.report().1, [ApprovalId::from("c")]);
    }

    #[test]
    fn an_agent_that_exits_holds_nothing() {
        let holding = Holding::default();
        holding.handing(Seq::new(2));
        holding.said(&EventBody::from(protocol::fixtures::approval_request("a", protocol::fixtures::to_run("ls"))));

        holding.said(&exited());

        assert_eq!(holding.report(), (Vec::new(), Vec::new()));
    }
}
