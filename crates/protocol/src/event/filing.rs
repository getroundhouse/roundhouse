use super::EventBody;
use crate::model::SubagentId;

impl EventBody {
    /// Stored beside the event, so the hub can find events by kind without parsing the log.
    pub fn kind(&self) -> &'static str {
        match self {
            EventBody::UserPrompt { .. } => "user_prompt",
            EventBody::PromptTaken { .. } => "prompt_taken",
            EventBody::PromptDropped { .. } => "prompt_dropped",
            EventBody::PromptUnconfirmed { .. } => "prompt_unconfirmed",
            EventBody::AgentStarted { .. } => "agent_started",
            EventBody::AgentInit { .. } => "agent_init",
            EventBody::AgentState { .. } => "agent_state",
            EventBody::AgentTasks { .. } => "agent_tasks",
            EventBody::TaskChanged { .. } => "task_changed",
            EventBody::OwnTurn(_) => "own_turn",
            EventBody::AgentLimits { .. } => "agent_limits",
            EventBody::SubagentStarted { .. } => "subagent_started",
            EventBody::SubagentContext { .. } => "subagent_context",
            EventBody::SubagentEnded { .. } => "subagent_ended",
            EventBody::Assistant { .. } => "assistant",
            EventBody::AgentUser { .. } => "agent_user",
            EventBody::ToolCallDropped { .. } => "tool_call_dropped",
            EventBody::TurnEnded { .. } => "turn_ended",
            EventBody::RequestFailed { .. } => "request_failed",
            EventBody::CommandAsked { .. } => "command_asked",
            EventBody::CommandStarted { .. } => "command_started",
            EventBody::CommandEnded { .. } => "command_ended",
            EventBody::ApprovalRequested { .. } => "approval_requested",
            EventBody::ApprovalResolved { .. } => "approval_resolved",
            EventBody::AgentExited { .. } => "agent_exited",
            EventBody::Notice { .. } => "notice",
            EventBody::AgentChanged { .. } => "agent_changed",
            EventBody::AgentMode { .. } => "agent_mode",
            EventBody::AgentOther { .. } => "agent_other",
            EventBody::CompactionAsked { .. } => "compaction_asked",
            EventBody::AgentCompacting { .. } => "agent_compacting",
            EventBody::AgentCompacted { .. } => "agent_compacted",
            EventBody::QuestionAsked { .. } => "question_asked",
            EventBody::QuestionWithdrawn { .. } => "question_withdrawn",
            EventBody::GoalBlocked { .. } => "goal_blocked",
            EventBody::GoalResolved { .. } => "goal_resolved",
            EventBody::GoalMet(_) => "goal_met",
            EventBody::ModelRerouted(_) => "model_rerouted",
            EventBody::CacheExpired { .. } => "cache_expired",
            EventBody::ConversationStarted { .. } => "conversation_started",
            EventBody::ChatTitleChecked(_) => "chat_title_checked",
            EventBody::WorkspaceTitleChecked(_) => "workspace_title_checked",
            EventBody::Diagnostic { .. } => "diagnostic",
            EventBody::Unknown => "unknown",
        }
    }

    /// The subagent this event starts, by the ID its agent gives it, or by its call in one recorded before subagents
    /// had their own IDs.
    pub fn subagent_started(&self) -> Option<SubagentId> {
        let EventBody::SubagentStarted { call, subagent, .. } = self else { return None };
        Some(subagent.clone().unwrap_or_else(|| SubagentId::of_call(call)))
    }

    /// `None` for the agent's events. Only what the agent and its CLI send can come from a subagent.
    pub fn subagent(&self) -> Option<&SubagentId> {
        match self {
            EventBody::Assistant { subagent, .. }
            | EventBody::AgentUser { subagent, .. }
            | EventBody::AgentOther { subagent, .. }
            | EventBody::RequestFailed { subagent, .. }
            | EventBody::Notice { subagent, .. } => subagent.as_ref(),
            EventBody::UserPrompt { .. }
            | EventBody::CompactionAsked { .. }
            | EventBody::PromptTaken { .. }
            | EventBody::PromptDropped { .. }
            | EventBody::PromptUnconfirmed { .. }
            | EventBody::AgentStarted { .. }
            | EventBody::AgentInit { .. }
            | EventBody::AgentState { .. }
            | EventBody::AgentTasks { .. }
            | EventBody::TaskChanged { .. }
            | EventBody::OwnTurn(_)
            | EventBody::AgentLimits { .. }
            | EventBody::ToolCallDropped { .. }
            | EventBody::SubagentStarted { .. }
            | EventBody::SubagentContext { .. }
            | EventBody::SubagentEnded { .. }
            | EventBody::TurnEnded { .. }
            | EventBody::CommandAsked { .. }
            | EventBody::CommandStarted { .. }
            | EventBody::CommandEnded { .. }
            | EventBody::ApprovalRequested { .. }
            | EventBody::ApprovalResolved { .. }
            | EventBody::AgentExited { .. }
            | EventBody::AgentMode { .. }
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
            | EventBody::ChatTitleChecked(_)
            | EventBody::WorkspaceTitleChecked(_)
            | EventBody::Diagnostic { .. }
            | EventBody::Unknown => None,
        }
    }
}
