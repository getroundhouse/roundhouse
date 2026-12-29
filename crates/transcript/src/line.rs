//! Whether the chat draws an item at all. The app draws by it, and the hub counts calls in a row by it.

use protocol::capability::calls::Call;
use protocol::client::reader::{Field, INLINE_COMMAND, Item};
use protocol::event::ContentBlock;

/// The bodies with no line in the chat. A pattern, so a match on the rest has to name each one.
#[macro_export]
macro_rules! no_line {
    () => {
        protocol::client::reader::Body::GoalBlocked { resolution: None, .. }
            | protocol::client::reader::Body::GoalResolved { .. }
            | protocol::client::reader::Body::QuestionWithdrawn { .. }
            | protocol::client::reader::Body::UserPrompt { from: protocol::model::PromptFrom::QuestionReply { .. }, .. }
            | protocol::client::reader::Body::PromptTaken { .. }
            | protocol::client::reader::Body::PromptDropped { .. }
            | protocol::client::reader::Body::PromptUnconfirmed { .. }
            | protocol::client::reader::Body::ToolCallDropped { .. }
            | protocol::client::reader::Body::AgentStarted { build: None, .. }
            | protocol::client::reader::Body::AgentStarted { previous_build: None, .. }
            | protocol::client::reader::Body::AgentInit { .. }
            | protocol::client::reader::Body::AgentState { .. }
            | protocol::client::reader::Body::AgentTasks { .. }
            | protocol::client::reader::Body::OwnTurn(
                protocol::capability::turns::OwnTurn::Scheduled
                    | protocol::capability::turns::OwnTurn::Goal
                    | protocol::capability::turns::OwnTurn::SubagentMessage
                    | protocol::capability::turns::OwnTurn::AfterCompaction
                    | protocol::capability::turns::OwnTurn::ServerFailed
                    | protocol::capability::turns::OwnTurn::Unknown,
            )
            | protocol::client::reader::Body::SubagentStarted { .. }
            | protocol::client::reader::Body::SubagentContext { .. }
            | protocol::client::reader::Body::SubagentEnded { .. }
            | protocol::client::reader::Body::TaskChanged { .. }
            | protocol::client::reader::Body::CompactionAsked { .. }
            | protocol::client::reader::Body::AgentCompacting { .. }
            | protocol::client::reader::Body::ChatTitleChecked(_)
            | protocol::client::reader::Body::WorkspaceTitleChecked(_)
            | protocol::client::reader::Body::Diagnostic { .. }
            | protocol::client::reader::Body::Unknown
    };
}

/// Or another item says it.
pub fn has_no_line(item: &Item) -> bool {
    item.said_in.is_some() || matches!(item.body, crate::no_line!())
}

/// Questions and plans appear with their approvals. Todos appear above the composer.
pub fn visible_call(block: &ContentBlock) -> Option<&Call> {
    let ContentBlock::Call { call, .. } = block else { return None };
    (!matches!(call, Call::Questions | Call::Plan | Call::Todos(_))).then_some(call)
}

/// A restored command keeps the same presentation as its preview and its Find passages.
pub fn chunked(item: &Item) -> bool {
    item.command_output()
        && (item.partials.iter().any(|part| part.field == Field::Output)
            || item.text(Field::Output).is_some_and(|s| s.len() > INLINE_COMMAND))
}
