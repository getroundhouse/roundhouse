//! Starting a chat in a new or existing workspace in the agent's project. Both take a prompt and files from
//! the caller's worktree. A new workspace also starts a follow until its first agent gets the prompt.

#[cfg(test)]
mod tests;

mod brief;
mod calls;
pub(super) mod chat;
mod files;
mod said;
pub(super) use calls::{START, definition, start};
