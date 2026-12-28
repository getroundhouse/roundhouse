use crate::capability::{Capability, approvals, background, context, output, turns};
use crate::event::{CompactedBy, CompactionOutcome, ContentBlock, EventBody, TaskKind};

/// Most events need none, since every agent says them.
pub fn needs(body: &EventBody) -> Vec<Capability> {
    match body {
        EventBody::Diagnostic { fact, .. } => fact.adapter_claim().into_iter().collect(),
        EventBody::AgentTasks { tasks, .. } => tasks.iter().map(|task| task_needs(task.kind)).collect(),
        EventBody::AgentLimits { .. } => vec![crate::capability::account::Capability::Limits.into()],
        EventBody::ModelRerouted(_) => vec![output::Capability::Rerouting.into()],
        EventBody::GoalBlocked { .. } | EventBody::GoalResolved { .. } | EventBody::GoalMet(_) => {
            vec![turns::Capability::Goals.into()]
        }
        EventBody::OwnTurn(_) => vec![turns::Capability::OwnTurns.into()],
        EventBody::SubagentStarted { .. } | EventBody::SubagentContext { .. } | EventBody::SubagentEnded { .. } => {
            vec![background::Capability::Subagents.into()]
        }
        EventBody::Assistant { blocks, .. } => {
            let thinks = blocks.iter().any(|block| matches!(block, ContentBlock::Thinking { .. }));
            thinks.then(|| output::Capability::Thinking.into()).into_iter().collect()
        }
        EventBody::TurnEnded { tokens, cost_usd, only_compacted, .. } => [
            tokens.is_some().then_some(Capability::from(turns::Capability::Tokens)),
            cost_usd.is_some().then_some(turns::Capability::Cost.into()),
            only_compacted.then_some(context::Capability::Compaction.into()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        EventBody::ApprovalRequested { request, .. } => request.needs(),
        EventBody::AgentMode { .. } => vec![approvals::Capability::Modes.into()],
        EventBody::AgentCompacting { written_chars, .. } => {
            written_chars.map(|_| context::Capability::CompactionProgress.into()).into_iter().collect()
        }
        EventBody::AgentCompacted { asked, outcome, .. } => compacted_needs(asked.is_some(), outcome),
        // The hub records the first six itself, so they have no run to claim anything.
        EventBody::CompactionAsked { .. }
        | EventBody::CommandAsked { .. }
        | EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. }
        | EventBody::QuestionAsked { .. }
        | EventBody::QuestionWithdrawn { .. }
        | EventBody::CacheExpired { .. }
        | EventBody::AgentChanged { .. }
        | EventBody::ConversationStarted { .. }
        | EventBody::UserPrompt { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::PromptUnconfirmed { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentInit { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentUser { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::AgentExited { .. }
        | EventBody::Notice { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        | EventBody::Unknown => Vec::new(),
    }
}

fn task_needs(kind: TaskKind) -> Capability {
    match kind {
        TaskKind::Subagent => background::Capability::Subagents.into(),
        TaskKind::Monitor | TaskKind::Command => background::Capability::BackgroundCommands.into(),
        TaskKind::Wait => background::Capability::ToolTasks.into(),
    }
}

fn compacted_needs(asked: bool, outcome: &CompactionOutcome) -> Vec<Capability> {
    let mut needs = Vec::new();
    if asked {
        needs.push(context::Capability::Compaction.into());
    }
    if let CompactionOutcome::Compacted { by, before_tokens, summary, .. } = outcome {
        if *by == CompactedBy::Agent {
            needs.push(context::Capability::AutoCompaction.into());
        }
        if before_tokens.is_some() {
            needs.push(context::Capability::CompactionTokens.into());
        }
        if summary.is_some() {
            needs.push(context::Capability::CompactionSummary.into());
        }
    }
    needs
}
