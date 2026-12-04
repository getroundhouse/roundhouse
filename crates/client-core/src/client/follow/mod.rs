//! What `RecordsFeed`, `OpenSession` and `OpenTerminal` share: following something a hub serves, on a separate
//! thread.

mod following;
mod thread;

pub(crate) use following::Carried;
pub use following::FollowError;
#[cfg(test)]
pub(super) use following::Unstarted;
pub(super) use following::{Following, Giver, Reach, Source, Teller};

#[cfg(test)]
mod tests;
