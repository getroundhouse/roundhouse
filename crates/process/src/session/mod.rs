//! Starting a program on a PTY without forking this process, since a child forked from a process with other threads
//! can abort on a Mac before it runs anything. `posix_spawn` forks nothing, but on a Mac it can't give what it starts
//! a controlling terminal. So this starts the daemon in its [`STARTS_IN_A_SESSION`](crate::STARTS_IN_A_SESSION) role, which
//! takes the PTY and then runs the program in its place. `docs/reference/starting-processes.md` has what was found.

mod asked;
mod leading;
mod starting;
#[cfg(test)]
mod tests;

pub(crate) use leading::exec_in_session;
pub use starting::OnPty;
