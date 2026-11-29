//! What the worker holds of one agent's line: the prompts and requests to compact it gave the agent that the agent
//! hasn't taken, each by where the hub recorded it, and the approvals the agent waits on.
//!
//! The hub's log has every prompt the agent hasn't read, and can't tell one the hub never sent from one the agent holds
//! until its next chance to read it. Only the worker can, so it says as each hub connects, in
//! [`RunningAgent`](protocol::worker::RunningAgent), and a hub that has restarted sends the rest of the line and no
//! more. An agent never outlives its worker, so what this keeps, in memory, is all there is to keep.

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
    /// Notes a prompt, or a request to compact, recorded at `seq`, as the agent is handed it, before it's handed over,
    /// since the agent can say it took it before the hub has the reply. [`Holding::refused`] takes it back if the agent
    /// didn't take it.
    pub(crate) fn handing(&self, seq: Seq) {
        self.held.lock().unread.insert(seq);
    }

    /// The agent wasn't handed what was recorded at `seq`, which it gave back, or kept for the turn's end.
    pub(crate) fn refused(&self, seq: Seq) {
        self.held.lock().unread.remove(&seq);
    }

    /// The agent was given the answer to `approval`.
    pub(crate) fn answered(&self, approval: &ApprovalId) {
        self.held.lock().approvals.remove(approval);
    }

    /// What the agent said, which settles what it holds: it took or dropped a prompt, asked for an approval, or had one
    /// settled some other way, or went.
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

    /// The prompts and requests to compact it holds, oldest first, and the approvals it waits on.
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
