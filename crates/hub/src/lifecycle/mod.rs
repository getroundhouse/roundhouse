//! The hub owns workspace admission. Worker evidence advances the operation that requested it.

mod decision;
mod owner;
#[cfg(test)]
mod tests;

pub use decision::{Action, Attempt, Evidence, Input, Phase, Risks, View, Work};
pub(crate) use decision::{Chats, Progress};
pub use owner::{Change, WorkspaceHandle};
pub(crate) use owner::{Observer, Running};
