//! Only project named fields. In particular a call's class is safe, while even its
//! identifier, server name and failure message can contain arbitrary provider text.

use std::sync::Arc;

use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::client::reader::{Body, Document, Item};
use protocol::event::diagnostic::Report;
use protocol::event::titles::{ChatTitleCheck, WorkspaceTitleCheck};
use protocol::event::{CommandEnd as End, CompactionOutcome, ContentBlock, EventBody, SessionEvent};
use protocol::prompt::PromptFrom;

use super::{Approval, Block, Command, CommandEnd, Compaction, Entry, Fact, Launch, Resolution, Sender, SettingId};

// Events and reader items share the same safe fields. Message blocks arrive together in the
// log and separately in the reader, which can start partway through a message.
macro_rules! recorded {
    ($body:expr, $kind:ident, $($pattern:pat => $fact:expr),+ $(,)?) => {{
        use $kind as E;
        match $body {
            $($pattern => $fact,)+
            E::ChatTitleChecked(check) => Fact::from(check.as_ref()),
            E::WorkspaceTitleChecked(check) => Fact::from(check.as_ref()),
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
            E::AgentMode { mode, .. } => Fact::AgentMode { mode: *mode },
            E::AgentExited { reason, code, signal, .. } => {
                Fact::AgentExited { reason: *reason, code: *code, signal: *signal }
            }
            E::QuestionAsked { .. } => Fact::QuestionAsked {},
            E::QuestionWithdrawn { asked, .. } => Fact::QuestionWithdrawn { asked: *asked },
            E::UserPrompt { from, .. } => Fact::UserPrompt { from: sender(from) },
            E::PromptTaken { prompt } => Fact::PromptTaken { prompt_seq: *prompt },
            E::PromptDropped { prompt } => Fact::PromptDropped { prompt_seq: *prompt },
            E::PromptUnconfirmed { prompt, withdrawn } => {
                Fact::PromptUnconfirmed { prompt_seq: *prompt, withdrawn: *withdrawn }
            }
            E::OwnTurn(_) => Fact::OwnTurn {},
            E::ApprovalRequested { request, asked_by, .. } => {
                Fact::ApprovalRequested { asks: approval(&request.asks), by_subagent: asked_by.is_some() }
            }
            E::ApprovalResolved { decision, by_setting, .. } => {
                Fact::ApprovalResolved { resolution: resolution(decision.as_deref()), by_setting: *by_setting }
            }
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
            E::ConversationStarted { .. } | E::Notice { .. } | E::Unknown => return None,
        }
    }};
}

impl Entry {
    pub fn recorded(event: &SessionEvent) -> Option<Self> {
        let fact = recorded!(&event.body, EventBody,
            EventBody::Assistant { blocks, first_index, .. } => {
                Fact::Assistant { blocks: markers(blocks.iter().enumerate(), first_index.unwrap_or_default()) }
            },
            EventBody::AgentUser { blocks, .. } => Fact::AgentUser { blocks: markers(blocks.iter().enumerate(), 0) },
            EventBody::CommandAsked { .. } => Fact::CommandAsked {},
            EventBody::CommandStarted { .. } => Fact::CommandStarted {},
            EventBody::CommandEnded { end, .. } => {
                Fact::CommandEnded { exit_code: if let End::Exited { status } = end { Some(*status) } else { None } }
            },
            EventBody::AgentLimits { .. } | EventBody::AgentOther { .. } => return None,
        );
        let mut entry = Self::new(event.seq, event.run, event.ts_ms, fact);
        entry.timing = event.timing;
        entry.subagent = event.subagent.is_some() || event.body.subagent().is_some();
        Some(entry)
    }

    /// Takes the loaded members of one event, in display order.
    pub fn from_items(document: &Document, members: &[Arc<Item>]) -> Option<Self> {
        let first = members.first()?;
        let blocks =
            members.iter().filter_map(|item| Some((usize::try_from(item.order.id.member).ok()?, item.block()?)));
        let fact = recorded!(&first.body, Body,
            Body::Assistant { first_index, .. } => {
                Fact::Assistant { blocks: markers(blocks, first_index.unwrap_or_default()) }
            },
            Body::AgentUser { .. } => Fact::AgentUser { blocks: markers(blocks, 0) },
            Body::Command(_) => Fact::CommandAsked {},
        );
        let mut entry = Self::new(first.order.id.seq, first.run, first.recorded_at_ms, fact);
        entry.timing = first.timing;
        entry.subagent = document.child.is_some();
        entry.derived = first.login;
        Some(entry)
    }
}

impl From<&ChatTitleCheck> for Fact {
    fn from(title: &ChatTitleCheck) -> Self {
        let check = &title.check;
        let selection = check.selection.as_ref();
        Fact::ChatTitleChecked {
            turn_seq: title.turn_seq,
            workspace_named: title.workspace_named,
            issue_headline_included: title.issue_headline_included,
            agent: title.agent,
            model: selection.and_then(|s| SettingId::new(s.model.as_str())),
            effort: selection.and_then(|s| SettingId::new(s.effort.as_str()?)),
            outcome: check.outcome,
            reason: check.reason,
            duration_ms: check.duration_ms,
            transition: title.transition,
            input_turn_seqs: title.input_turn_seqs.clone(),
            prior_summary_seq: title.prior_summary_seq,
        }
    }
}

impl From<&WorkspaceTitleCheck> for Fact {
    fn from(title: &WorkspaceTitleCheck) -> Self {
        let check = &title.check;
        let selection = check.selection.as_ref();
        Fact::WorkspaceTitleChecked {
            agent: selection.map(|s| s.agent),
            model: selection.and_then(|s| SettingId::new(s.model.as_str())),
            effort: selection.and_then(|s| SettingId::new(s.effort.as_str()?)),
            outcome: check.outcome,
            reason: check.reason,
            duration_ms: check.duration_ms,
            chats: title.chats,
            summaries: title.summaries,
            changed_titles: title.changed_titles,
        }
    }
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
        Asks::Call { .. } | Asks::Computer { .. } => Approval::Call,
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

fn markers<'a>(blocks: impl Iterator<Item = (usize, &'a ContentBlock)>, first: u32) -> Vec<Block> {
    let first = usize::try_from(first).unwrap_or_default();
    blocks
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
