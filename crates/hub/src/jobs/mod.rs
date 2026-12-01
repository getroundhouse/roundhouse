//! Each runs on a task of its own, so whatever decides what's due never waits on one. One still running at its limit is
//! stopped where it is, and its after-step runs, however it ended, to put back what it may have left. A job's work is
//! written to be dropped at any `await`, but for what it runs [`uncut`].

mod kind;
mod progress;
mod running;
mod supervising;
#[cfg(test)]
mod tests;
mod uncut;

pub(crate) use kind::JobKind;
use progress::Progress;
pub(crate) use progress::step;
pub(crate) use running::{Ended, Jobs, Limits, NotStarted};
pub(crate) use uncut::uncut;
