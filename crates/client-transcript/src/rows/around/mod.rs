//! Read the model before drawing a message so the renderer borrows only the frame's items.

mod block;
mod failures;
mod heard;
mod nearby;
mod on_computer;
mod outputs;
mod reply;
mod settled;
mod subagent;

pub(crate) use failures::redrawn_with;
pub(super) use failures::{Started, Tries, Try};
pub(super) use heard::Heard;
pub(super) use on_computer::OnComputer;
pub(crate) use outputs::Outputs;
pub(super) use reply::{Answer, Outcome, Reply};
pub(super) use settled::{AnswerTo, Settled};
pub(super) use subagent::{Names, Subagent};

#[cfg(test)]
mod tests;

mod neighbors;
use neighbors::NEAR;
pub(crate) use neighbors::retry_at;
pub(super) use neighbors::{Answers, Around, Asked, Asking, BlockAround, Closes, asks_questions, denied};
