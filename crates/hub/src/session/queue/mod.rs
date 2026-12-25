//! The queue: prompts waiting for the agent to finish, each sent as a new turn, and compactions asked for while
//! it worked.
//!
//! The first in the queue is sent once the agent is idle and has taken every prompt it was sent, since one sent before
//! then would fold into the turn it's about to start. It's held once the person stops a turn, and once the agent goes
//! away mid-turn or fails, since a prompt sent after a failure, such as a usage limit, could fail as the turn did.

#[cfg(test)]
use protocol::model::Seq;

#[cfg(test)]
pub(super) mod tests;

mod delivery;
mod waking;

pub(super) use delivery::{IfOneIsQueued, QueueWatch};
pub(super) use waking::Due;
