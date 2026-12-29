use protocol::event::EventBody;

use crate::AgentError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Started,
    Wrote { subagent: bool },
    TurnEnded,
    Other,
}

pub(super) fn work(body: &EventBody) -> Work {
    match body {
        EventBody::AgentInit { .. } => Work::Started,
        // A failed request is said in the model's place, as what it wrote would have been.
        EventBody::Assistant { subagent, .. } | EventBody::RequestFailed { subagent, .. } => {
            Work::Wrote { subagent: subagent.is_some() }
        }
        // A compaction empties most of the context, so it's news as much as something written.
        EventBody::AgentCompacted { .. } => Work::Wrote { subagent: false },
        EventBody::TurnEnded { .. } => Work::TurnEnded,
        EventBody::UserPrompt { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::PromptUnconfirmed { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentUser { .. }
        | EventBody::ApprovalRequested { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::AgentExited { .. }
        | EventBody::Notice { .. }
        | EventBody::AgentMode { .. }
        | EventBody::SubagentStarted { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::SubagentEnded { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        | EventBody::AgentCompacting { .. }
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
        | EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. }
        // Not sent by this adapter, which says the account's limits in a report.
        | EventBody::AgentLimits { .. }
        | EventBody::ChatTitleChecked(_)
        | EventBody::WorkspaceTitleChecked(_)
        | EventBody::Diagnostic { .. }
        | EventBody::Unknown => Work::Other,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    Unsupported,
    Exited,
}

impl Over {
    /// Only a CLI that doesn't know the request ends asking, since any other failure may not come twice.
    pub(super) fn after(error: &AgentError) -> Option<Over> {
        matches!(error, AgentError::UnknownRequest(_)).then_some(Over::Unsupported)
    }
}
