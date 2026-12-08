use client_core::calls::{self, Failure, Recorded, ResultForm, Returned};
use client_core::session_log::SessionLog;
use protocol::capability::calls::CallOutput;
use protocol::event::{ContentBlock, Denied, EventBody, FileChange, Hunk, SessionEvent};
use protocol::model::{Seq, ToolUseId};

use super::{NEAR, blocks_of, nearby};
use crate::attachments::{self, Carried};
use crate::transcript::Model;

pub(in crate::rows) enum Reply {
    /// So far or ever: its result may be on its way, or its turn may have ended first.
    Nothing,
    Result(Answer),
    /// The call was dropped, as the log says with `ToolCallDropped`, so to the agent it was never made.
    Dropped,
}

impl Reply {
    /// A result stands even after the log says the call was dropped, since what said so only saw what came next.
    pub(super) fn to(log: &SessionLog, m: &Model, seq: Seq, id: &ToolUseId) -> Self {
        let mut dropped = false;
        for event in nearby::events_after(log, seq, NEAR) {
            if let Some(answer) = answer_in(event, id, m) {
                return Reply::Result(answer);
            }
            dropped |= matches!(&event.body, EventBody::ToolCallDropped { tool_use_id } if tool_use_id == id);
        }
        if dropped { Reply::Dropped } else { Reply::Nothing }
    }

    pub(super) fn of(block: &ContentBlock, m: &Model) -> Self {
        Answer::of(block, m).map_or(Reply::Nothing, Reply::Result)
    }

    pub(in crate::rows) fn result(&self) -> Option<&Answer> {
        if let Reply::Result(answer) = self { Some(answer) } else { None }
    }

    /// The answer to `call`, which for one of the hub's browser shows what came back without the hub's summary, since
    /// the call's line says it.
    pub(super) fn answering(self, call: Option<Recorded<'_>>) -> Self {
        match self {
            Reply::Result(answer) if call.is_some_and(|call| call.browser().is_some()) => {
                Reply::Result(answer.without_summary())
            }
            reply @ (Reply::Nothing | Reply::Result(_) | Reply::Dropped) => reply,
        }
    }
}

pub(in crate::rows) struct Answer {
    pub(in crate::rows) is_error: bool,
    text: String,
    /// Boxed, since it's larger than the rest, and every [`Reply`] takes the room of one with an answer.
    pub(in crate::rows) output: Box<CallOutput>,
    /// When its agent said.
    pub(in crate::rows) change: Option<FileChange>,
    pub(in crate::rows) images: Vec<Carried>,
    /// Only for the model, so `text` holds none of it.
    pub(in crate::rows) encrypted: bool,
    /// The form of its text, which says how it's read if it failed.
    form: ResultForm,
    /// Its denial, which isn't a failure, so it's said apart.
    denied: Option<Denied>,
}

pub(in crate::rows) enum Outcome<'a> {
    Ran(&'a str),
    Failed(Failure<'a>),
    /// The person denied the call, which isn't a failure, and the tool sent back nothing.
    Denied(&'a Denied),
}

impl Answer {
    pub(in crate::rows) fn outcome(&self) -> Outcome<'_> {
        match (&self.denied, self.is_error) {
            (Some(denied), _) => Outcome::Denied(denied),
            (None, true) => Outcome::Failed(Failure::read(&self.text, self.form)),
            (None, false) => Outcome::Ran(&self.text),
        }
    }

    pub(in crate::rows) fn failure(&self) -> Option<Failure<'_>> {
        if let Outcome::Failed(failure) = self.outcome() { Some(failure) } else { None }
    }

    /// The text it shows, which for one that failed is without what says how, which the line under its call says, so a
    /// result reads the same whichever form it was recorded in.
    pub(in crate::rows) fn shown(&self) -> &str {
        self.failure().map_or(self.text.as_str(), |failure| failure.output)
    }

    pub(in crate::rows) fn success(&self) -> Option<&str> {
        if let Outcome::Ran(text) = self.outcome() { Some(text) } else { None }
    }

    pub(in crate::rows) fn images(&self) -> &[Carried] {
        if self.success().is_some() { &self.images } else { &[] }
    }

    /// The text it sent back, unless that's blank and it sent back images too, which are then all there is to show.
    pub(in crate::rows) fn text_beside_images(&self) -> Option<&str> {
        let text = self.shown();
        (!text.trim().is_empty() || self.images().is_empty()).then_some(text)
    }

    /// Whether the call goes on in the background, so what it sent back is only what it had by then, as
    /// [`calls::in_the_background`] says.
    pub(in crate::rows) fn in_the_background(&self) -> bool {
        calls::in_the_background(&self.output)
    }

    /// When its agent said which they were.
    pub(in crate::rows) fn hunks(&self) -> Option<&[Hunk]> {
        let Some(FileChange::Changed { hunks }) = &self.change else { return None };
        (!hunks.is_empty()).then_some(hunks.as_slice())
    }

    fn without_summary(self) -> Self {
        match calls::without_summary(&self.output) {
            Some(text) => Self { text, ..self },
            None => self,
        }
    }

    fn of(block: &ContentBlock, m: &Model) -> Option<Answer> {
        let returned = Returned::of(block)?;
        Some(Answer {
            is_error: returned.is_error,
            change: returned.change.cloned(),
            images: attachments::carried(m, returned.images.iter().copied()),
            encrypted: returned.encrypted,
            output: Box::new(returned.output.clone()),
            form: returned.form(),
            denied: returned.denied.cloned(),
            text: returned.text,
        })
    }
}

/// A tool's result comes on the user's side, except one the API ran itself, such as the advisor, whose comes from the
/// agent.
fn answer_in(event: &SessionEvent, id: &ToolUseId, m: &Model) -> Option<Answer> {
    let result = blocks_of(&event.body)
        .iter()
        .find(|block| matches!(block, ContentBlock::CallResult { tool_use_id, .. } if tool_use_id == id))?;
    Answer::of(result, m)
}
