//! Each the same failure as the one before, which the hub says of each as it records it, so every client shows them as
//! one.

use protocol::event::{Again, EventBody, RequestFailure, TurnOutcome};
use protocol::model::{Seq, SessionId};

use crate::store::{Places, Store, StoreError};

/// What ends the row, such as the next prompt, nearly always comes within a few events of the failure, or the log ends
/// first, so a small read is enough.
pub(crate) const READ_AT_ONCE: (u32, u64) = (64, 256 * 1024);

/// The agent's own newest failed request, while nothing since has ended its row, as [`keeps`] says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Failing {
    pub(super) failure: RequestFailure,
    pub(super) last: Seq,
    pub(super) times: u32,
}

#[derive(Debug)]
pub(in super::super) enum FailingAfter {
    /// It leaves them as they were.
    Keeps,
    /// It ends the row.
    Ends,
    /// It's the agent's own failed request, failing for the `times`th time in a row.
    Fails { failure: RequestFailure, times: u32 },
}

impl Failing {
    /// If it's the same failure.
    fn again(&self, failure: &RequestFailure) -> Option<Again> {
        (self.failure == *failure).then_some(Again { previous: self.last, times: self.times.saturating_add(1) })
    }

    /// Reads back the agent's own newest failed request, if nothing since has ended its row, so a session started again
    /// between two failures still says the second repeats the first. Only the agent's own events are read, since none
    /// of a subagent's ends a row.
    pub(crate) fn recorded(store: &Store, id: &SessionId) -> Result<Option<Self>, StoreError> {
        let Some(newest) = store.newest_own_failure(id)? else { return Ok(None) };
        let EventBody::RequestFailed { failure, again, .. } = newest.body else { return Ok(None) };
        let (limit, bytes) = READ_AT_ONCE;
        let mut from = newest.place.next();
        loop {
            let places = Places { subagent: None, from, through: None };
            let (since, _) = store.read_places(id, places, limit, bytes, false)?;
            let Some(last) = since.last() else { break };
            if !since.iter().all(|event| keeps(&event.body)) {
                return Ok(None);
            }
            from = last.place.next();
        }
        Ok(Some(Self { failure, last: newest.seq, times: again.map_or(1, |again| again.times) }))
    }
}

/// Only the hub says what one repeats, so a subagent's says nothing, whatever it came with.
pub(super) fn after(failing: Option<&Failing>, body: &mut EventBody) -> FailingAfter {
    if let EventBody::RequestFailed { subagent, failure, again, .. } = body {
        if subagent.is_some() {
            *again = None;
            return FailingAfter::Keeps;
        }
        *again = failing.and_then(|failing| failing.again(failure));
        return FailingAfter::Fails { failure: failure.clone(), times: again.map_or(1, |again| again.times) };
    }
    if keeps(body) { FailingAfter::Keeps } else { FailingAfter::Ends }
}

/// Everything of a subagent's keeps them, since its tab shows it, and so does what the agent does by itself that comes
/// to nothing else. What the log records of the person ends the row, and so does anything the agent says or does, the
/// agent going or starting, and anything this build can't tell.
pub(super) fn keeps(body: &EventBody) -> bool {
    if body.subagent().is_some() {
        return true;
    }
    match body {
        EventBody::Diagnostic { .. }
        | EventBody::AgentInit { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentLimits { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::SubagentEnded { .. }
        | EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. } => true,
        // A turn the agent started by itself can end with nothing said, as when its CLI doesn't try while it's
        // limited, and anything it said would have ended the row already.
        EventBody::TurnEnded { outcome, request_failed, .. } => *request_failed || *outcome == TurnOutcome::Success,
        EventBody::UserPrompt { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentExited { .. }
        | EventBody::Assistant { .. }
        | EventBody::AgentUser { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::CommandAsked { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::ApprovalRequested { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::Notice { .. }
        | EventBody::AgentMode { .. }
        | EventBody::SubagentStarted { .. }
        | EventBody::AgentCompacting { .. }
        | EventBody::AgentCompacted { .. }
        | EventBody::QuestionAsked { .. }
        | EventBody::QuestionWithdrawn { .. }
        | EventBody::GoalBlocked { .. }
        | EventBody::GoalResolved { .. }
        | EventBody::GoalMet(_)
        | EventBody::ModelRerouted(_)
        | EventBody::CacheExpired { .. }
        | EventBody::AgentChanged { .. }
        | EventBody::ConversationStarted { .. }
        | EventBody::Unknown => false,
    }
}
