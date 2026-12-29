//! The hub keeps subagent records by this, in the transaction that records each event.

use super::record::{Subagent, SubagentStatus};
use crate::event::{ContentBlock, EventBody, SessionEvent, TaskOutcome};
use crate::model::{ModelName, Rev, SubagentId, ToolUseId};

#[derive(Clone, Debug, PartialEq)]
pub enum TouchedSubagents {
    /// The one with this ID.
    One(SubagentId),
    /// The one with this ID, which starts again if it ended, and the one the call started, since a call starts only
    /// one.
    Starting { subagent: SubagentId, call: ToolUseId },
    /// Every one still working, since an agent that exits takes them with it.
    Working,
}

impl Subagent {
    /// Every record [`Subagent::note`] reads for `event`, or `None` for one that says nothing of a subagent.
    pub fn touched_by(event: &SessionEvent) -> Option<TouchedSubagents> {
        Some(match saying(event)? {
            Saying::Started(start) => TouchedSubagents::Starting { subagent: start.subagent, call: start.call.clone() },
            Saying::Context { subagent, .. } | Saying::Ended { subagent, .. } | Saying::Worked { subagent, .. } => {
                TouchedSubagents::One(subagent.clone())
            }
            Saying::Exited => TouchedSubagents::Working,
        })
    }

    /// Gives back only the records it changed, so one it leaves as it was keeps its revision. `held` holds at least
    /// those [`Subagent::touched_by`] names. A start may add one, which has no revision yet.
    pub fn note<'a>(held: &'a mut Vec<Subagent>, event: &SessionEvent) -> Vec<&'a mut Subagent> {
        let at = event.ts_ms;
        let Some(saying) = saying(event) else { return Vec::new() };
        match saying {
            Saying::Started(start) => started(held, event, start).into_iter().collect(),
            // Only while it works, since its end has the last word, and only a count that differs.
            Saying::Context { subagent, tokens } => {
                let Some(it) = working(held, subagent).filter(|it| it.context_tokens != Some(tokens)) else {
                    return Vec::new();
                };
                it.context_tokens = Some(tokens);
                vec![it]
            }
            // What it's done lately is only kept while it works. An end that counts no tokens leaves the count it had.
            Saying::Ended { subagent, outcome, report, context_tokens } => {
                let Some(it) = working(held, subagent) else { return Vec::new() };
                (it.status, it.ended_at_ms, it.lately) = (SubagentStatus::ended(outcome), Some(at), None);
                it.report.clone_from(report);
                it.context_tokens = context_tokens.or(it.context_tokens);
                vec![it]
            }
            Saying::Exited => {
                let mut stopped = Vec::new();
                for it in held.iter_mut().filter(|it| it.status == SubagentStatus::Working) {
                    (it.status, it.ended_at_ms, it.lately) = (SubagentStatus::Stopped, Some(at), None);
                    stopped.push(it);
                }
                stopped
            }
            Saying::Worked { subagent, blocks, model, wrote } => {
                worked(held, subagent, blocks, model, wrote).into_iter().collect()
            }
        }
    }
}

enum Saying<'a> {
    Started(Start<'a>),
    Context {
        subagent: &'a SubagentId,
        tokens: u64,
    },
    Ended {
        subagent: &'a SubagentId,
        outcome: TaskOutcome,
        report: &'a Option<String>,
        context_tokens: Option<u64>,
    },
    Exited,
    /// `wrote` says it's from the subagent's side, so its text is what it wrote.
    Worked {
        subagent: &'a SubagentId,
        blocks: &'a [ContentBlock],
        model: Option<&'a String>,
        wrote: bool,
    },
}

struct Start<'a> {
    subagent: SubagentId,
    call: &'a ToolUseId,
    kind: &'a Option<String>,
    description: &'a Option<String>,
    prompt: &'a Option<String>,
    in_background: bool,
}

fn saying(event: &SessionEvent) -> Option<Saying<'_>> {
    match &event.body {
        EventBody::SubagentStarted { call, kind, description, prompt, in_background, .. } => {
            let subagent = event.body.subagent_started()?;
            let in_background = *in_background;
            Some(Saying::Started(Start { subagent, call, kind, description, prompt, in_background }))
        }
        EventBody::SubagentContext { subagent, tokens } => Some(Saying::Context { subagent, tokens: *tokens }),
        EventBody::SubagentEnded { subagent, outcome, report, context_tokens } => {
            Some(Saying::Ended { subagent, outcome: *outcome, report, context_tokens: *context_tokens })
        }
        EventBody::AgentExited { .. } => Some(Saying::Exited),
        // Its calls and what it wrote come from its side, and what came back for its calls from the user's.
        EventBody::Assistant { blocks, model, .. } => {
            Some(Saying::Worked { subagent: event.subagent.as_ref()?, blocks, model: model.as_ref(), wrote: true })
        }
        EventBody::AgentUser { blocks, .. } => {
            Some(Saying::Worked { subagent: event.subagent.as_ref()?, blocks, model: None, wrote: false })
        }
        EventBody::UserPrompt { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::PromptUnconfirmed { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentInit { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentLimits { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::TurnEnded { .. }
        | EventBody::CommandAsked { .. }
        | EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. }
        | EventBody::ApprovalRequested { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::Notice { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::AgentMode { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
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

/// One that starts again after it ended, as Claude's does when it's messaged, works again under the call that first
/// started it, timed from when it started again. Another call can't start one that's already a subagent's.
fn started<'a>(held: &'a mut Vec<Subagent>, event: &SessionEvent, start: Start<'_>) -> Option<&'a mut Subagent> {
    let Start { subagent, call, kind, description, prompt, in_background } = start;
    if let Some(again) = held.iter().position(|it| it.id == subagent) {
        let again = &mut held[again];
        if again.status == SubagentStatus::Working {
            return None;
        }
        (again.status, again.in_background, again.started_at_ms) =
            (SubagentStatus::Working, in_background, event.ts_ms);
        (again.ended_at_ms, again.report, again.report_repeats) = (None, None, Vec::new());
        return Some(again);
    }
    if held.iter().any(|it| it.call == *call) {
        return None;
    }
    held.push(Subagent {
        session_id: event.session_id.clone(),
        id: subagent,
        call: call.clone(),
        kind: kind.clone(),
        description: description.clone(),
        prompt: prompt.clone(),
        in_background,
        model: None,
        status: SubagentStatus::Working,
        started_at_ms: event.ts_ms,
        ended_at_ms: None,
        context_tokens: None,
        calls: 0,
        lately: None,
        report: None,
        rev: Rev::default(),
        report_repeats: Vec::new(),
    });
    held.last_mut()
}

fn worked<'a>(
    held: &'a mut [Subagent],
    subagent: &SubagentId,
    blocks: &[ContentBlock],
    model: Option<&String>,
    wrote: bool,
) -> Option<&'a mut Subagent> {
    let it = held.iter_mut().find(|it| it.id == *subagent)?;
    let mut changed = false;
    if let Some(model) = model
        && let Ok(model) = ModelName::try_from(model.clone())
        && it.model.as_ref() != Some(&model)
    {
        it.model = Some(model);
        changed = true;
    }
    let made = blocks.iter().filter(|block| matches!(block, ContentBlock::Call { .. })).count();
    it.calls = it.calls.saturating_add(u32::try_from(made).unwrap_or(u32::MAX));
    changed |= made > 0;
    if it.status == SubagentStatus::Working {
        let mut lately = it.lately.clone().unwrap_or_default();
        if lately.add(blocks, wrote) {
            it.lately = Some(lately);
            changed = true;
        }
    }
    changed.then_some(it)
}

fn working<'a>(held: &'a mut [Subagent], subagent: &SubagentId) -> Option<&'a mut Subagent> {
    held.iter_mut().find(|it| it.id == *subagent && it.status == SubagentStatus::Working)
}
