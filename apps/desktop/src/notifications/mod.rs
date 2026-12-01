//! The chat being read is never told of, since it's in view, though it counts on the Dock's badge while it needs them.

#[cfg(test)]
mod tests;

mod watch;
pub(crate) use watch::{APP_ID, Came, Watch};
#[cfg(test)]
pub(crate) use watch::{Changes, Why};
