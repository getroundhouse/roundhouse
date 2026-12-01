//! Text the agent is still writing, which isn't in the log, since the finished message arrives as an event and replaces
//! it. The hub and clients apply the same rules through [`Tail`], so they can't disagree about what it holds.

#[cfg(test)]
use crate::event::EventBody;
#[cfg(test)]
use crate::model::{MessageId, RunId, Seq};

#[cfg(test)]
mod carrying_on;
#[cfg(test)]
mod compacting;
#[cfg(test)]
mod covering;
#[cfg(test)]
mod laws;
#[cfg(test)]
mod retrying;

#[cfg(test)]
mod tests;

mod cover_line;
mod parts;
mod stream;
pub use cover_line::Covering;
pub use stream::{
    BlockKind, Compacting, DeltaChange, InBackground, Retrying, StreamDelta, Tail, TailBlock, TailMessage,
};
