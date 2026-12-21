//! A reader holds the items in one window. Their positions index rows across the whole transcript.

mod approvals;
#[cfg(any(test, feature = "testing"))]
mod fixtures;
mod items;
mod log;
mod outline;
mod position;
mod prompts;
#[cfg(test)]
mod restart;
#[cfg(test)]
mod retention;
#[cfg(test)]
mod switching;
#[cfg(test)]
mod tests;
mod window;

pub use approvals::RecordedApprovals;
#[cfg(any(test, feature = "testing"))]
pub use fixtures::MAX_LOADED_EVENTS;
pub use log::{Changes, ChatRetry, SessionLog};
pub use position::Position;
pub use prompts::PromptState;
