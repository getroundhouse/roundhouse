//! Goes by the time it's given rather than the clock, so its rules are tested with made-up times.

#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use tokio::time::Instant;

#[cfg(test)]
use super::Hold;

#[cfg(test)]
mod tests;

mod deadlines;
pub(super) use deadlines::{Delays, Step, Timing};
