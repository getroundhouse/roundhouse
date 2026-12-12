//! The `computer` server's tools, which use the apps on the worker's machine through a helper for each chat, as
//! `docs/decisions/computer-use-helper.md` says. The helper decides what each action does, so a call is read into one
//! of its actions, and its answer passed on, once the hub has allowed it.

mod calling;
mod chats;
mod definitions;
mod input;
#[cfg(test)]
mod tests;

pub(super) use calling::call;
pub use chats::ComputerHelper;
pub(crate) use chats::{Computers, Lease};
pub(super) use definitions::{INSTRUCTIONS, definitions};
