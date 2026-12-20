//! Attaches to a worker an earlier build left listening on a socket.
//!
//! Goes at worker protocol 7: every worker of a build since dials its hub.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::attach;
#[cfg(windows)]
pub(super) use windows::attach;
