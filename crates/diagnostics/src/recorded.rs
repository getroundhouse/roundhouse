//! Only project named fields. In particular a call's class is safe, while even its
//! identifier, server name and failure message can contain arbitrary provider text.

use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::event::diagnostic::Report;
use protocol::event::{CompactionOutcome, ContentBlock, EventBody, SessionEvent};
use protocol::prompt::PromptFrom;

use super::{Approval, Block, Command, CommandEnd, Compaction, Entry, Fact, Launch, Resolution, Sender};

impl Entry {
    pub fn recorded(event: &SessionEvent) -> Option<Self> {
        let fact = recorded(&event.body)?;
        let mut entry = Self::new(event.seq, event.run, event.ts_ms, fact);
        entry.timing = event.timing;
        entry.subagent = event.subagent.is_some() || event.body.subagent().is_some();
        Some(entry)
    }
}

#[expect(clippy::too_many_lines, reason = "one arm for each recorded event, including those that never surface")]
fn recorded(body: &EventBody) -> Option<Fact> {
    use EventBody as E;
    Some(match body {
        E::Diagnostic { fact, .. } => {
            if **fact == Report::Unknown {
                return None;
            }
            Fact::Report(**fact)
        }
        E::AgentChanged { from, to, .. } => Fact::AgentChanged { from: *from, to: *to },
        E::AgentStarted { pid, resumed, login, capabilities, .. } => Fact::AgentStarted {
            pid: *pid,
            resumed: *resumed,
            login: login.map(|supplied| Launch::for_run(supplied, capabilities.as_deref())),
        },
        E::AgentInit { launch_only, mode, .. } => Fact::AgentInit { launch_only: *launch_only, mode: *mode },
        E::AgentState { state } => Fact::AgentState { state: *state },
        E::AgentMode { mode } => Fact::AgentMode { mode: *mode },
        E::AgentExited { reason, code, signal, .. } => {
            Fact::AgentExited { reason: *reason, code: *code, signal: *signal }
        }
        E::QuestionAsked { .. } => Fact::QuestionAsked {},
        E::QuestionWithdrawn { asked, .. } => Fact::QuestionWithdrawn { asked: *asked },
        E::UserPrompt { from, .. } => Fact::UserPrompt { from: sender(from) },
        E::PromptTaken { prompt } => Fact::PromptTaken { prompt_seq: *prompt },
        E::PromptDropped { prompt } => Fact::PromptDropped { prompt_seq: *prompt },
        E::OwnTurn(_) => Fact::OwnTurn {},
        E::ApprovalRequested { request, asked_by, .. } => {
            Fact::ApprovalRequested { asks: approval(&request.asks), by_subagent: asked_by.is_some() }
        }
        E::ApprovalResolved { decision, by_setting, .. } => {
            Fact::ApprovalResolved { resolution: resolution(decision.as_deref()), by_setting: *by_setting }
        }
        E::Assistant { blocks, first_index, .. } => {
            Fact::Assistant { blocks: markers(blocks, first_index.unwrap_or_default()) }
        }
        E::AgentUser { blocks, .. } => Fact::AgentUser { blocks: markers(blocks, 0) },
        E::ModelRerouted(reroute) => {
            Fact::ModelRerouted { after_models: reroute.after_models, after_ms: reroute.after_ms }
        }
        E::RequestFailed { failure, again, .. } => Fact::RequestFailed {
            failure_kind: failure.kind,
            http_status: failure.http_status,
            again: *again,
            resets_at_ms: failure.resets_at_ms,
        },
        E::TurnEnded { outcome, duration_ms, tokens, only_compacted, request_failed, .. } => Fact::TurnEnded {
            outcome: *outcome,
            duration_ms: *duration_ms,
            tokens: *tokens,
            only_compacted: *only_compacted,
            request_failed: *request_failed,
        },
        E::ToolCallDropped { .. } => Fact::ToolCallDropped {},
        E::AgentTasks { tasks, stopped } => Fact::AgentTasks { active: tasks.len(), stopped: stopped.len() },
        E::TaskChanged { change, .. } => Fact::TaskChanged { change: *change },
        E::SubagentStarted { in_background, .. } => Fact::SubagentStarted { in_background: *in_background },
        E::SubagentEnded { outcome, context_tokens, .. } => {
            Fact::SubagentEnded { outcome: *outcome, context_tokens: *context_tokens }
        }
        E::GoalBlocked { .. } => Fact::GoalBlocked {},
        E::GoalResolved { blocked, .. } => Fact::GoalResolved { blocked: *blocked },
        E::GoalMet(_) => Fact::GoalMet {},
        E::SubagentContext { tokens, .. } => Fact::SubagentContext { tokens: *tokens },
        E::CompactionAsked { .. } => Fact::CompactionAsked {},
        E::AgentCompacting { written_chars } => Fact::AgentCompacting { written_chars: *written_chars },
        E::AgentCompacted { asked, outcome, .. } => {
            Fact::AgentCompacted { asked: *asked, outcome: compaction(outcome) }
        }
        E::CacheExpired { idle_ms, read_tokens, written_tokens } => {
            Fact::CacheExpired { idle_ms: *idle_ms, read_tokens: *read_tokens, written_tokens: *written_tokens }
        }
        E::AgentLimits { .. }
        | E::AgentOther { .. }
        | E::ConversationStarted { .. }
        | E::Notice { .. }
        | E::Unknown => return None,
    })
}

fn sender(from: &PromptFrom) -> Sender {
    match from {
        PromptFrom::QuestionReply { .. } => Sender::QuestionReply,
        PromptFrom::Person => Sender::Person,
        PromptFrom::ProposalResponse { .. } => Sender::ProposalResponse,
        PromptFrom::Session { .. } => Sender::Session,
        PromptFrom::Follow { .. } => Sender::Follow,
        PromptFrom::FreshContext => Sender::FreshContext,
        PromptFrom::Unknown => Sender::Unknown,
    }
}

fn approval(asks: &Asks) -> Approval {
    match asks {
        Asks::Call { .. } => Approval::Call,
        Asks::Questions { .. } => Approval::Questions,
        Asks::Plan { .. } => Approval::Plan,
        Asks::Network { .. } => Approval::Network,
        Asks::Access { .. } => Approval::Access,
        Asks::Server(_) => Approval::Server,
        Asks::Unknown => Approval::Unknown,
    }
}

fn resolution(decision: Option<&Decision>) -> Resolution {
    match decision {
        None => Resolution::Cancelled,
        Some(Decision::Allow { .. }) => Resolution::Allowed,
        Some(Decision::Deny { .. }) => Resolution::Denied,
        Some(Decision::Answer { .. }) => Resolution::Answered,
        Some(Decision::ApprovePlan { .. }) => Resolution::ApprovedPlan,
        Some(Decision::KeepPlanning { .. }) => Resolution::KeptPlanning,
        Some(Decision::Grant { .. }) => Resolution::Granted,
        Some(Decision::Respond(_)) => Resolution::Responded,
        Some(Decision::Unknown) => Resolution::Unknown,
    }
}

fn compaction(outcome: &CompactionOutcome) -> Compaction {
    match outcome {
        CompactionOutcome::Compacted { by, before_tokens, after_tokens, took_ms, .. } => Compaction::Compacted {
            by: *by,
            before_tokens: *before_tokens,
            after_tokens: *after_tokens,
            took_ms: *took_ms,
        },
        CompactionOutcome::Failed { .. } => Compaction::Failed,
        CompactionOutcome::Unknown => Compaction::Unknown,
    }
}

fn markers(blocks: &[ContentBlock], first: u32) -> Vec<Block> {
    let first = usize::try_from(first).unwrap_or_default();
    blocks
        .iter()
        .enumerate()
        .filter_map(|(offset, block)| {
            let index = first.saturating_add(offset);
            match block {
                ContentBlock::Call { call, .. } => Some(Block::Call { index, class: call.kind() }),
                ContentBlock::CallResult { output, is_error, denied, .. } => Some(Block::Result {
                    index,
                    command: command(output),
                    is_error: *is_error,
                    denied: denied.is_some(),
                }),
                ContentBlock::Text { .. }
                | ContentBlock::Thinking { .. }
                | ContentBlock::Image { .. }
                | ContentBlock::Unknown => None,
            }
        })
        .collect()
}

fn command(output: &CallOutput) -> Option<Command> {
    let CallOutput::Command(command) = output else { return None };
    let ended = match command.ended {
        Ended::Exited => CommandEnd::Exited,
        Ended::TimedOut => CommandEnd::TimedOut,
        Ended::Stopped => CommandEnd::Stopped,
        Ended::Backgrounded { .. } => CommandEnd::Backgrounded,
        Ended::Unknown => CommandEnd::Unknown,
    };
    Some(Command { ended, exit_code: command.exit_code, took_ms: command.took_ms })
}
