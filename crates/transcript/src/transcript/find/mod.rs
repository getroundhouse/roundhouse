//! The transcript holds a window of the log, so it counts what the rows it holds draw itself, and client-core's search
//! reads the rest of the chat around each event the hub says holds the text, for it to count what the other rows draw.
//! Which match is shown, and what the bar says, stays on the device.
//!
//! Events are known by their position in the log, which is their place among the agent's events.

mod bar;
mod count;
mod stepping;
mod stretch;
#[cfg(any(test, feature = "testing"))]
mod testing;

#[cfg(test)]
mod tests;

mod query;
pub(crate) use query::Finding;
use query::is_loaded;
#[cfg(test)]
use query::{More, changed_to_count, count_held, first_match, held_to_count, says};
pub(super) use stepping::in_view;
