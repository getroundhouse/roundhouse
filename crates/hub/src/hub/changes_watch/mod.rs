//! A workspace's worker watches its worktree while a client follows the workspace. The hub never starts a worker so
//! that it can watch: it tells one that something else started.

mod telling;
#[cfg(test)]
mod tests;
mod watches;

pub(super) use watches::Watches;
