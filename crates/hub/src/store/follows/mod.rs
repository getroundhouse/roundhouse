//! Stopping a chat ends its follows, as closing it or archiving its workspace does. A trigger in their migration ends
//! any left.

#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId};

use super::{OneValue, Store, StoreError, lock, text_of};

#[cfg(test)]
mod chat_tests;
#[cfg(test)]
pub(in crate::store) mod scripted;
#[cfg(test)]
mod tests;

pub(super) mod chats;
pub(super) use chats::ensure_on;
mod asked;
pub use asked::FollowAsked;
mod follow_rows;
use follow_rows::{FollowColumns, follow_from_row, told_from_row};
pub(super) use follow_rows::{follow_by_key, insert_on, open_follows_on, open_for_chat_on, stopped_on};
mod kinds;

mod remote;
mod reporting;
pub(super) use reporting::{asked_on, reported_on, waits_on};

mod telling;
pub use telling::Judged;
mod told;
pub use told::{StackPlace, Told, ToldOf, ToldProblem};
