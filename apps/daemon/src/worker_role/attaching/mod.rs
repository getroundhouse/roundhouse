//! Attaches to a worker an earlier build left listening on a socket. This goes at the next break of the worker
//! protocol, as `docs/decisions/hub-speaks-previous-version.md` says.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::attach;
#[cfg(windows)]
pub(super) use windows::attach;
