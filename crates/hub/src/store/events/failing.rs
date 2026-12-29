use protocol::event::{Again, EventBody, RequestFailure, TurnOutcome};
use protocol::model::{Seq, SessionId};
use rusqlite::{Transaction, params};

use super::super::{Columns, StoreError, columns, required_json_at, seq_column, seq_of};

columns! { struct Entry { seq, body } }

pub(super) fn newest_own_failure() -> String {
    format!(
        "SELECT {} FROM events WHERE session_id = ? AND kind = 'request_failed' AND subagent IS NULL
         ORDER BY seq DESC LIMIT 1",
        Entry::LIST
    )
}

/// Whether the agent's own request failed as its last did, with nothing in between to end the row. It's asked of the
/// log, so it's the same after the hub restarts.
pub(in crate::store) fn again_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    failure: &RequestFailure,
) -> Result<Option<Again>, StoreError> {
    let c = Entry::at(0);
    let mut statement = tx.prepare_cached(&newest_own_failure())?;
    let mut rows = statement.query([chat.as_str()])?;
    let Some(row) = rows.next()? else { return Ok(None) };
    let previous: Seq = seq_of(row, c.seq)?;
    let EventBody::RequestFailed { failure: last, again, .. } = required_json_at(row, c.body)? else {
        return Ok(None);
    };
    if last != *failure {
        return Ok(None);
    }
    let since = format!(
        "SELECT {} FROM events WHERE session_id = ? AND subagent IS NULL AND seq > ? ORDER BY seq",
        Entry::LIST
    );
    let mut statement = tx.prepare_cached(&since)?;
    let mut rows = statement.query(params![chat.as_str(), seq_column(previous)])?;
    while let Some(row) = rows.next()? {
        if !keeps(&required_json_at(row, c.body)?) {
            return Ok(None);
        }
    }
    Ok(Some(Again { previous, times: again.map_or(1, |again| again.times).saturating_add(1) }))
}

/// Whether the agent's failures go on being in a row after `body`. One that only says how the chat is going keeps it.
fn keeps(body: &EventBody) -> bool {
    match body {
        EventBody::ChatTitleChecked(_)
        | EventBody::WorkspaceTitleChecked(_)
        | EventBody::Diagnostic { .. }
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
        | EventBody::PromptUnconfirmed { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentExited { .. }
        | EventBody::Assistant { .. }
        | EventBody::AgentUser { .. }
        | EventBody::ToolCallDropped { .. }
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
        | EventBody::CommandAsked { .. }
        | EventBody::Unknown => false,
    }
}
