//! Starting a program apart from this process without forking it, since a child forked from a process with other
//! threads can abort on a Mac before it runs anything. `posix_spawn` forks nothing, but Rust can't ask it for a new
//! session, and on a Mac it can't give what it starts a controlling terminal. So this starts the daemon in its
//! [`STARTS_IN_A_SESSION`](crate::STARTS_IN_A_SESSION) role, which leads a new session, takes the PTY when it's
//! started on one, and then runs the program in its place. `docs/reference/starting-processes.md` has what was found.

mod asked;
mod leading;
mod starting;
#[cfg(test)]
mod tests;

pub(crate) use leading::exec_in_session;
pub use starting::OnPty;
pub(crate) use starting::{detached, spawn_leading};
