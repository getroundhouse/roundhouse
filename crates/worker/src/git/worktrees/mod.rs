//! The lock every worker on the machine takes around git commands that change a repository's worktrees or read them
//! all, since `git worktree add` writes an entry a file at a time, and a command that reads every entry, such as
//! `git fetch`, fails on one whose `commondir` isn't written yet. An agent's git commands don't take it.

mod locking;
#[cfg(test)]
pub(crate) mod tests;

pub(super) use locking::{Changing, Hold, Worktrees, held};
