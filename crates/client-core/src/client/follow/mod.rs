//! What `RecordsFeed`, `TranscriptReader` and `OpenTerminal` share: following something a hub serves, on a separate
//! thread.

mod following;
mod thread;

pub(crate) use following::Carried;
pub use following::FollowError;
pub(super) use following::{Following, Giver, Reach, Shared, Source};

#[cfg(test)]
mod tests;
