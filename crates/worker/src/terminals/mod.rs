//! The shells a workspace's terminals run, each in a PTY in the worktree.

mod process_records;
mod running;
mod shell;

pub(crate) use running::Terminals;
