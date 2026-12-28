//! A job per CLI, script or terminal, held by the worker. Closing its last handle also ends descendants
//! whose immediate parent exited before a stop, which a snapshot of the process tree can't find.

mod job;
mod starting;
#[cfg(test)]
mod tests;

pub use job::Job;
pub use starting::{GroupChild, let_go, spawn_group};
