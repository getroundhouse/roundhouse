//! A reader holds the items in one window. Their positions index rows across the whole transcript.

#[cfg(any(test, feature = "testing"))]
mod fixtures;
mod items;
mod log;
mod outline;
mod position;
mod prompts;
#[cfg(test)]
mod retention;
mod row;
#[cfg(test)]
mod switching;
#[cfg(test)]
mod tests;
mod waiting;
mod window;

#[cfg(any(test, feature = "testing"))]
pub use fixtures::MAX_LOADED_EVENTS;
pub use log::{Changes, ChatRetry, TranscriptLog};
pub use position::Position;
pub use prompts::PromptState;
pub use row::{Drawn, End, Recorded, Row};
