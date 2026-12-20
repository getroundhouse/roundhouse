//! Making another worktree for a workspace's work, in `.children/` beside the workspaces.

#[cfg(test)]
mod tests;

mod making;
pub(crate) use making::add_child_worktree;
