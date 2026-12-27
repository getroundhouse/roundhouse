//! Which of the agent's steps a request that's waiting came from. A request names no step, so it's told by what they
//! share.

use std::borrow::Cow;
use std::rc::Rc;

use ::transcript::calls::{Answer, Prepared, RemoteCommand};
use protocol::client::reader::Item;
use protocol::computer::Asked;
use protocol::event::ContentBlock;
use protocol::model::{Seq, ToolUseId};

/// A step the person can still be asked about.
pub(crate) struct Awaiting<'a> {
    pub(crate) seq: Seq,
    pub(crate) id: &'a ToolUseId,
    computer: &'a str,
    command: &'a str,
    folder: Option<&'a str>,
}

/// How a step stands with the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Review {
    /// Its request has the card.
    Now,
    /// Its request comes after another one.
    Next,
    /// More than one step could match the pending request.
    Unclear,
}

impl Review {
    /// For the step of a request that comes after another one.
    pub(crate) const NEXT_WORDS: &str = "Next for review";
}

impl<'a> Awaiting<'a> {
    pub(crate) fn of(item: &'a Item) -> Option<Self> {
        let Some(ContentBlock::Call { id, call }) = item.block() else { return None };
        let run = RemoteCommand::of::<()>(call, None)?;
        let prepare = |_, output| Rc::new(Prepared::new(Cow::Borrowed(output)));
        let answer = Answer::for_item(item, false, prepare, |_| ());
        RemoteCommand::of(call, answer.as_ref())?.awaited_on()?;
        item.dropped.is_none().then_some(Self {
            seq: item.order.id.seq,
            id,
            computer: run.computer()?,
            command: run.command(),
            folder: run.asked_folder(),
        })
    }

    fn could_be(&self, asked: &Asked) -> bool {
        let Asked::Run { on, command, .. } = asked else { return false };
        self.computer == on.id.as_str() && self.command == command.trim()
    }

    fn names_folder(&self, asked: &Asked) -> bool {
        let Asked::Run { cwd, .. } = asked else { return false };
        self.folder == Some(cwd.as_str()) && self.could_be(asked)
    }

    /// `waiting` lists requests oldest first. Returns `None` if none can match this step.
    pub(crate) fn review(&self, waiting: &[&Asked], steps: &[Self]) -> Option<Review> {
        if !waiting.iter().any(|asked| self.could_be(asked)) {
            return None;
        }
        let own = only_match(waiting, steps, self, Self::could_be)
            .or_else(|| only_match(waiting, steps, self, Self::names_folder));
        Some(match own {
            Some(0) => Review::Now,
            Some(_) => Review::Next,
            None => Review::Unclear,
        })
    }
}

/// The one request that `step` fits, if no other step fits it.
fn only_match<'a>(
    waiting: &[&Asked],
    steps: &[Awaiting<'a>],
    step: &Awaiting<'a>,
    fits: impl Fn(&Awaiting<'a>, &Asked) -> bool,
) -> Option<usize> {
    let mut fitting = (0..).zip(waiting).filter(|(_, asked)| fits(step, asked));
    let (at, asked) = fitting.next()?;
    let alone = fitting.next().is_none() && steps.iter().filter(|other| fits(other, asked)).count() == 1;
    alone.then_some(at)
}
