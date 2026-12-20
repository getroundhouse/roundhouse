//! What drawing one event needs from the rest of the log and the model, read while they're held, so nothing is held
//! while it's drawn.

mod failures;
mod heard;
mod nearby;
mod outputs;
mod reply;
mod settled;
mod subagent;

pub(crate) use failures::redrawn_with;
pub(super) use failures::{Started, Tries, Try};
pub(super) use heard::Heard;
pub(crate) use outputs::Outputs;
pub(super) use reply::{Answer, Outcome, Reply};
pub(super) use settled::{AnswerTo, Settled};
pub(super) use subagent::{Names, Subagent};

#[cfg(test)]
mod tests;

mod neighbors;
pub(super) use neighbors::{Answers, Around, Asked, BlockAround, Closes, Opening, asks_questions, block_key, denied};
pub(crate) use neighbors::{NEAR, blocks_of, drawn_with_its_call, retry_at};
