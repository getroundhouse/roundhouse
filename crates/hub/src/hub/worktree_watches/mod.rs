//! A workspace's worker watches its worktree's branches, and its changes while a client follows it. The hub never
//! starts a worker so that it can watch.

mod keeping;
mod readings;
#[cfg(test)]
mod tests;
mod watched;
