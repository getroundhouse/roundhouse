//! Starting a workspace in the agent's project, with a chat whose agent gets the prompt it writes, and the files from
//! its worktree the prompt carries, which the asking chat follows through its queue until that agent has it. It answers
//! once the hub has recorded the start.

#[cfg(test)]
mod tests;

mod calls;
mod files;
mod said;
pub(super) use calls::{START, definition, start};
