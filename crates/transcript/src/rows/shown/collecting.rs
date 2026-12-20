use client_core::session_log::{Position, Row, SessionLog};
use protocol::event::{ContentBlock, EventBody, SessionEvent, TurnOutcome};
use protocol::find::Needle;
use protocol::model::Seq;

use super::super::around::{Around, BlockAround, Opening, blocks_of, drawn_with_its_call};
use super::super::message::visible_call;
use super::super::rendering::drawn_in_row;
use super::super::tools;
use crate::find;
use crate::find::{Part, TextId};
use crate::folds::Fold;
use crate::images_apart::images_apart;
use crate::item_key::ItemKey;
use crate::transcript::Model;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) id: TextId,
    pub(crate) matches: usize,
    /// Outermost first.
    pub(crate) opens: Vec<(ItemKey, Fold)>,
}

/// In the order it draws them. A row whose event is drawn in another's, such as a call's result, draws none itself,
/// and one that settled a prompt draws the prompt.
pub(crate) fn of_row(log: &SessionLog, m: &Model, needle: &Needle, ix: usize) -> Vec<Found> {
    let Row::Event(event) = log.row(ix) else { return Vec::new() };
    let mut found = drawn_in_row(log, event).map_or_else(Vec::new, |drawn| in_message(log, m, needle, drawn));
    if let Some(lines) = &m.diagnostics
        && let Some(words) = lines.words(event.seq, m.recorded_agent(event))
    {
        for (part, text) in words {
            let matches = needle.ranges(&text).count();
            if matches > 0 {
                found.push(Found { id: (ItemKey::Diagnostic(event.seq), part), matches, opens: Vec::new() });
            }
        }
    }
    found
}

/// The palette can also point to a recorded prompt still waiting at the end of the chat.
pub(crate) fn in_message(log: &SessionLog, m: &Model, needle: &dyn find::Pattern, event: &SessionEvent) -> Vec<Found> {
    let mut gather = Gather { needle, found: Vec::new(), opens: Vec::new() };
    let around = Around::read_as(log, m, event.seq, &event.body, Opening::All);
    of_event(event, &around, &mut gather);
    gather.found
}

/// The position's row, unless it's a prompt, drawn where it was settled, and the rows of the calls any of its results
/// are drawn with. A prompt at the end is in none that's found in, and so is 0, where no event is.
pub(crate) fn rows_drawing(log: &SessionLog, position: Position) -> Vec<usize> {
    let Some(own) = position.row() else { return Vec::new() };
    let Row::Event(event) = log.row(own) else { return vec![own] };
    if matches!(event.body, EventBody::UserPrompt { .. }) {
        return log.row_drawing(event.seq).filter(|row| *row < log.row_count()).into_iter().collect();
    }
    // A call found near it is loaded, so the log has its row.
    let row_of = |call: Seq| log.row_of(call);
    let mut rows = vec![own];
    for block in blocks_of(&event.body) {
        if let ContentBlock::CallResult { tool_use_id, .. } = block
            && let Some(call) = drawn_with_its_call(log, event.seq, tool_use_id).and_then(row_of)
        {
            rows.push(call);
        }
    }
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// The position's row too, which draws nothing of it when it's drawn in another's.
pub(crate) fn rows_to_count(log: &SessionLog, position: Position) -> Vec<usize> {
    let mut rows = rows_drawing(log, position);
    rows.extend(position.row());
    rows.sort_unstable();
    rows.dedup();
    rows
}

#[cfg(test)]
pub(crate) fn count(log: &SessionLog, needle: &str, ix: usize) -> usize {
    let needle = Needle::new(needle).unwrap();
    of_row(log, &Model::default(), &needle, ix).iter().map(|found| found.matches).sum()
}

pub(in crate::rows) struct Gather<'n> {
    pub(super) needle: &'n dyn find::Pattern,
    pub(super) found: Vec<Found>,
    pub(super) opens: Vec<(ItemKey, Fold)>,
}

impl Gather<'_> {
    pub(in crate::rows) fn plain(&mut self, key: &ItemKey, part: Part, text: &str) {
        self.add(key, part, self.needle.count(text));
    }

    /// Recorded Markdown, if what it renders has matches, as `super::super::written` draws it.
    pub(in crate::rows) fn written(&mut self, key: &ItemKey, part: Part, text: &str) {
        self.add(key, part, find::markdown::count(self.needle, &images_apart(text)));
    }

    pub(in crate::rows) fn inside(&mut self, key: &ItemKey, fold: Fold, gather: impl FnOnce(&mut Self)) {
        self.opens.push((key.clone(), fold));
        gather(self);
        self.opens.pop();
    }

    fn blocked_goal(&mut self, key: &ItemKey, objective: &str) {
        self.inside(key, Fold::Output, |gather| gather.plain(key, Part::GoalBlocked, objective));
    }

    pub(super) fn add(&mut self, key: &ItemKey, part: Part, matches: usize) {
        if matches > 0 {
            self.found.push(Found { id: (key.clone(), part), matches, opens: self.opens.clone() });
        }
    }
}

fn of_event(event: &SessionEvent, around: &Around, gather: &mut Gather) {
    let seq = event.seq;
    match &event.body {
        // Only ordinary prompts show their text. Answers and news have their own presentation.
        EventBody::UserPrompt { client_msg_id, prompt, from } if prompt.says_anything() && from.is_written() => {
            gather.written(&ItemKey::prompt(seq, client_msg_id.as_ref()), Part::Prompt, &prompt.text);
        }
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => {
            for (block, drawing) in blocks.iter().zip(&around.blocks) {
                of_block(block, drawing, gather);
            }
        }
        EventBody::GoalBlocked { goal, resolution: Some(_), .. } => {
            gather.blocked_goal(&ItemKey::Event(seq, 0), &goal.objective);
        }
        EventBody::GoalMet(goal) => gather.plain(&ItemKey::Event(seq, 0), Part::GoalMet, &goal.objective),
        EventBody::Notice { message, .. } => gather.written(&ItemKey::Event(seq, 0), Part::Notice, message),
        // One said in a later failure's card is the same failure, so only the card's words are found.
        EventBody::RequestFailed { failure, .. } if !around.failures.in_a_later_card() => {
            gather.written(&ItemKey::Event(seq, 0), Part::FailedRequest, &failure.message);
        }
        // A turn that ended on a failed request draws nothing, since the request's card says why.
        EventBody::TurnEnded { outcome: TurnOutcome::Error, errors, request_failed: false, .. } if let Some(error) = errors.first() => {
                gather.plain(&ItemKey::Event(seq, 0), Part::TurnError, error);
        }
        EventBody::AgentExited { reason, stderr_tail, .. } => {
            if let Some(printed) = super::super::exit_output(*reason, stderr_tail) {
                gather.plain(&ItemKey::Event(seq, 0), Part::Exit, printed);
            }
        }
        EventBody::QuestionAsked { .. }
        | EventBody::QuestionWithdrawn { .. }
        | EventBody::GoalBlocked { resolution: None, .. }
        | EventBody::GoalResolved { .. }
        | EventBody::UserPrompt { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::ApprovalRequested { .. }
        | EventBody::TurnEnded { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::AgentMode { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentInit { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentLimits { .. }
        | EventBody::SubagentStarted { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::SubagentEnded { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        // What a compaction says, and the summary it opens to, aren't found.
        | EventBody::CompactionAsked { .. }
        | EventBody::AgentCompacting { .. }
        | EventBody::AgentCompacted { .. }
        | EventBody::ModelRerouted(_)
        | EventBody::CacheExpired { .. }
        | EventBody::AgentChanged { .. }
        | EventBody::ConversationStarted { .. }
        | EventBody::Diagnostic { .. }
        | EventBody::Unknown => {}
    }
}

fn of_block(block: &ContentBlock, drawing: &BlockAround, gather: &mut Gather) {
    let key = &drawing.key;
    match block {
        ContentBlock::Text { text, .. } => gather.written(key, Part::Text, text),
        ContentBlock::Thinking { text } if text.is_empty() => {}
        ContentBlock::Thinking { text } => gather.inside(key, Fold::Thinking, |gather| {
            gather.written(key, Part::Thinking, text);
        }),
        ContentBlock::Call { .. } => {
            // A proposal opens in its own tab.
            let recorded = visible_call(block).filter(|_| drawing.proposal.is_none());
            if let Some(recorded) = recorded {
                let call = |gather: &mut Gather| tools::shown(key, recorded, drawing, gather);
                if let Some((member, _)) = &drawing.group {
                    gather.inside(member.key(), Fold::Calls, call);
                } else {
                    call(gather);
                }
            }
        }
        ContentBlock::CallResult { .. } if drawing.with_call => {}
        ContentBlock::CallResult { .. } => {
            if let Some(answer) = drawing.reply.result() {
                tools::shown_result(key, answer, gather);
            }
        }
        ContentBlock::Image { .. } | ContentBlock::Unknown => {}
    }
}
