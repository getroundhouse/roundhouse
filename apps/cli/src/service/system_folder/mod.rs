//! The copy of a build that `hub install` keeps for every user of a machine, and the `roundhouse` on their PATH. A
//! hub's own builds are in its user's data directory, where it updates itself, so anything that user runs can replace
//! them. What an administrator runs as root, and what `sudo -u <the hub's user> roundhouse` finds, is this copy, which
//! only an administrator can change.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::{SystemFolder, make_for_everyone};
#[cfg(windows)]
pub(super) use windows::{SystemFolder, make_for_everyone};
