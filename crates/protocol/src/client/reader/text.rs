use super::{Body, Command, CommandState, Field, Item, ItemId};
use crate::capability::calls::{Call, CallOutput};
use crate::event::{CompactionOutcome, ContentBlock};
use crate::model::Seq;

// Both reading and replacing a passage must select the same field, including a result on another event.
macro_rules! select {
    ($item:ident, $field:ident, $borrow:ident, $first:ident, $last:ident $(, $mut:tt)?) => {{
        let Item { body, reply, invocations, .. } = $item;
        match $field {
            Field::Body => match body {
                Body::Assistant { block: Some(ContentBlock::Text { text, .. } | ContentBlock::Thinking { text, .. }), .. }
                | Body::AgentUser { block: Some(ContentBlock::Text { text, .. } | ContentBlock::Thinking { text, .. }) } => Some(text),
                Body::UserPrompt { prompt, .. } => Some(& $($mut)? prompt.text),
                Body::Notice { message, .. } => Some(message),
                Body::RequestFailed { failure, .. } => Some(& $($mut)? failure.message),
                Body::TurnEnded { outcome: crate::event::TurnOutcome::Error, errors, .. } => errors.$first(),
                Body::TurnEnded { result, .. } => result.$borrow(),
                Body::GoalBlocked { goal, .. } => Some(& $($mut)? goal.objective),
                Body::GoalMet(goal) => Some(& $($mut)? goal.objective),
                Body::SubagentStarted { prompt, .. } => prompt.$borrow(),
                Body::SubagentEnded { report, .. } => report.$borrow(),
                Body::AgentCompacted { outcome: CompactionOutcome::Compacted { summary, .. }, .. } => summary.$borrow(),
                Body::AgentCompacted { outcome: CompactionOutcome::Failed { error }, .. } => error.$borrow(),
                _ => None,
            },
            Field::Command | Field::Output if let Body::Command(remote) = body => {
                let Command { command, state, .. } = & $($mut)? **remote;
                match state {
                    _ if $field == Field::Command => Some(command),
                    CommandState::Ended(ended) => Some(& $($mut)? ended.output),
                    _ => None,
                }
            }
            Field::Command | Field::Content | Field::Output => {
                let (Body::Assistant { block: Some(block), .. } | Body::AgentUser { block: Some(block) }) = body else {
                    return None;
                };
                match ($field, block) {
                    (Field::Command, ContentBlock::Call { call: Call::Command(c), .. }) => Some(& $($mut)? c.command),
                    (Field::Command, ContentBlock::Call { call: Call::Monitor(c), .. }) => Some(& $($mut)? c.command),
                    (Field::Content, ContentBlock::Call { call: Call::Write(c), .. }) => Some(& $($mut)? c.content),
                    (Field::Content, ContentBlock::Call { call: Call::WriteInput(c), .. }) => Some(& $($mut)? c.text),
                    (Field::Content, ContentBlock::Call { call: Call::Subagent(c), .. }) => Some(& $($mut)? c.prompt),
                    (Field::Content, ContentBlock::Call { call: Call::MessageSubagent(c), .. }) => Some(& $($mut)? c.message),
                    (Field::Output, block) => {
                        let output = if let Some(linked) = reply {
                            & $($mut)? linked.output
                        } else if let ContentBlock::CallResult { output, .. } = block {
                            output
                        } else {
                            return None;
                        };
                        match output {
                            CallOutput::Command(c) => Some(& $($mut)? c.output),
                            CallOutput::Words { text } | CallOutput::Page { text, .. } => Some(text),
                            CallOutput::Report { report } => Some(report),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            Field::Report => invocations.$last()?.report.$borrow(),
        }
    }};
}

impl Item {
    pub fn block(&self) -> Option<&ContentBlock> {
        if let Body::Assistant { block, .. } | Body::AgentUser { block } = &self.body { block.as_ref() } else { None }
    }

    pub fn command_output(&self) -> bool {
        self.reply.as_ref().is_some_and(|reply| matches!(reply.output, CallOutput::Command(_)))
            || matches!(self.block(), Some(ContentBlock::CallResult { output: CallOutput::Command(_), .. }))
    }

    /// What said how the command ended, for an item that's one.
    fn ended(&self) -> Option<ItemId> {
        let Body::Command(command) = &self.body else { return None };
        if let CommandState::Ended(ended) = &command.state { Some(ended.source) } else { None }
    }

    pub fn text(&self, field: Field) -> Option<&str> {
        select!(self, field, as_ref, first, last).map(String::as_str)
    }

    fn text_mut(&mut self, field: Field) -> Option<&mut String> {
        select!(self, field, as_mut, first_mut, last_mut, mut)
    }

    pub fn version(&self, field: Field) -> Option<Seq> {
        self.text(field)?;
        let source = match field {
            Field::Output => self.reply.as_ref().map(|reply| reply.source).or_else(|| self.ended()),
            Field::Report => self.invocations.last()?.end,
            Field::Body | Field::Command | Field::Content => None,
        };
        Some(source.unwrap_or(self.order.id).seq)
    }

    /// Replace the preview in a local copy. For a Find excerpt the caller keeps its start offset.
    pub fn restore(&mut self, field: Field, text: String) -> bool {
        let Some(slot) = self.text_mut(field) else { return false };
        *slot = text;
        self.partials.retain(|partial| partial.field != field);
        true
    }
}
