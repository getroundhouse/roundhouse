//! The shells a workspace's terminals run, each in a PTY in the worktree.

mod process_records;
mod running;
mod shell;
#[cfg(test)]
#[cfg(unix)]
mod tests;

pub(crate) use running::Terminals;
