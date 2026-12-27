use protocol::capability::calls::Call;
use protocol::client::reader::{Body, Delivery, Field, INLINE_COMMAND, Item, Partial};
use protocol::event::{ContentBlock, ExitReason, TurnOutcome};
use protocol::find::Needle;

use crate::{Fold, Part, markdown, tools};

/// A restored command keeps the same presentation as its preview and its Find passages.
pub fn chunked(item: &Item) -> bool {
    item.command_output()
        && (item.partials.iter().any(|part| part.field == Field::Output)
            || item.text(Field::Output).is_some_and(|s| s.len() > INLINE_COMMAND))
}

#[derive(Default)]
pub struct Count<'a> {
    pub inline: usize,
    /// Only an output the item actually shows should be searched in separate passages.
    pub output: Option<&'a Partial>,
}

pub fn count<'a>(item: &'a Item, title: Option<&str>, needle: &Needle) -> Count<'a> {
    let mut count = Count::default();
    if item.delivery == Delivery::Waiting {
        return count;
    }
    let partial = item.partials.iter().find(|part| part.field == Field::Output && item.command_output());
    // Use the same open form as a selected passage, even when the preview starts with whitespace.
    let preview = partial.and_then(|_| item.text(Field::Output));
    visit(item, title, preview, true, &mut |part, _, text, written| {
        if partial.is_some() && part == Part::Output {
            count.output = partial;
            return;
        }
        let mut add = |leaf: &str| count.inline += needle.ranges(leaf).count();
        if written {
            markdown::visit(text, &mut add);
        } else {
            add(text);
        }
    });
    count
}

pub(crate) type Emit<'a> = dyn FnMut(Part, &[Fold], &str, bool) + 'a;

/// Visits searchable parts in reading order, including a waiting prompt for a palette jump.
/// The callback gets the folds to open, outermost first, and whether the text is Markdown.
/// A proposal's record supplies the title of its answer. The caller skips calls that made proposals.
pub fn visit(item: &Item, title: Option<&str>, output: Option<&str>, structured: bool, emit: &mut Emit<'_>) {
    if item.paired.is_some() || item.repeated_by.is_some() {
        return;
    }
    if let Some(block) = item.block() {
        content(item, block, output, structured, emit);
        return;
    }
    other(&item.body, title, emit);
}

fn other(body: &Body, title: Option<&str>, emit: &mut Emit<'_>) {
    match body {
        Body::UserPrompt { from, .. } if from.responds_to().is_some() => {
            if let Some(title) = title {
                emit(Part::Title, &[], title.trim(), false);
            }
        }
        Body::UserPrompt { prompt, from, .. } if from.is_written() && prompt.says_anything() => {
            emit(Part::Prompt, &[], &prompt.text, true);
        }
        Body::GoalBlocked { goal, resolution: Some(_), .. } => {
            emit(Part::GoalBlocked, &[Fold::Output], &goal.objective, false);
        }
        Body::GoalMet(goal) => emit(Part::GoalMet, &[], &goal.objective, false),
        Body::Command(command) => tools::remote_command(command, emit),
        Body::Notice { message, .. } => emit(Part::Notice, &[], message, true),
        Body::RequestFailed { failure, .. } => emit(Part::FailedRequest, &[], &failure.message, true),
        Body::TurnEnded {
            outcome: TurnOutcome::Error, errors, request_failed: false, only_compacted: false, ..
        } if let Some(error) = errors.first() => {
            emit(Part::TurnError, &[], error, false);
        }
        Body::AgentExited { reason, stderr_tail, .. } => {
            if let Some(printed) = exit_output(*reason, stderr_tail) {
                emit(Part::Exit, &[], printed, false);
            }
        }
        Body::Assistant { .. }
        | Body::AgentUser { .. }
        | Body::QuestionAsked { .. }
        | Body::QuestionWithdrawn { .. }
        | Body::GoalBlocked { resolution: None, .. }
        | Body::GoalResolved { .. }
        | Body::UserPrompt { .. }
        | Body::ApprovalRequested { .. }
        | Body::TurnEnded { .. }
        | Body::ApprovalResolved { .. }
        | Body::AgentMode { .. }
        | Body::PromptTaken { .. }
        | Body::PromptDropped { .. }
        | Body::ToolCallDropped { .. }
        | Body::AgentStarted { .. }
        | Body::AgentInit { .. }
        | Body::AgentState { .. }
        | Body::AgentTasks { .. }
        | Body::OwnTurn(_)
        | Body::SubagentStarted { .. }
        | Body::SubagentContext { .. }
        | Body::SubagentEnded { .. }
        | Body::TaskChanged { .. }
        | Body::CompactionAsked { .. }
        | Body::AgentCompacting { .. }
        | Body::AgentCompacted { .. }
        | Body::ModelRerouted(_)
        | Body::CacheExpired { .. }
        | Body::AgentChanged { .. }
        | Body::ConversationStarted { .. }
        | Body::Diagnostic { .. }
        | Body::Unknown => {}
    }
}

fn content(item: &Item, block: &ContentBlock, output: Option<&str>, structured: bool, emit: &mut Emit<'_>) {
    match block {
        ContentBlock::Text { text, .. } => emit(Part::Text, &[], text, true),
        ContentBlock::Thinking { text } if text.is_empty() => {}
        ContentBlock::Thinking { text } => emit(Part::Thinking, &[Fold::Thinking], text, true),
        ContentBlock::Call { .. } | ContentBlock::CallResult { .. } => {
            tools::visit(item, block, output, structured, emit);
        }
        ContentBlock::Image { .. } | ContentBlock::Unknown => {}
    }
}

/// Questions and plans appear with their approvals. Todos appear above the composer.
pub fn visible_call(block: &ContentBlock) -> Option<&Call> {
    let ContentBlock::Call { call, .. } = block else { return None };
    (!matches!(call, Call::Questions | Call::Plan | Call::Todos(_))).then_some(call)
}

pub fn exit_output(reason: ExitReason, stderr_tail: &[String]) -> Option<&str> {
    match reason {
        ExitReason::Requested | ExitReason::HubRestart => None,
        ExitReason::WorkerLost | ExitReason::Unexpected | ExitReason::StartFailed | ExitReason::Unknown => {
            stderr_tail.last().map(String::as_str)
        }
    }
}
