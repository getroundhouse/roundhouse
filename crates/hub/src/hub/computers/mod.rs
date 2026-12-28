//! The hub checks permission before calling a connected desktop to run a command for a chat.

mod asking;
mod calling;
mod commands;
mod granting;
mod kept;
mod offers;
mod recorded;
mod state;
#[cfg(test)]
pub(in crate::hub) mod tests;

pub(in crate::hub) use asking::Asking;
pub(in crate::hub) use commands::{CommandAsked, ComputerOffered};
pub(in crate::hub) use kept::{CommandState, CommandView, Ran};
pub(crate) use offers::{ClientLink, Joined};
pub(super) use state::Computers;
