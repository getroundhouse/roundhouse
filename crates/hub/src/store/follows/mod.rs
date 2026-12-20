//! Closing a chat or archiving a workspace ends its follows, telling the agent of each told through the queue. A
//! trigger in their migration ends any left.

#[cfg(test)]
use std::collections::HashSet;

#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId};

use super::{OneValue, Store, StoreError, lock, text_of};

#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod tests;

pub(super) mod chats;
pub(super) use chats::ensure_on;
mod asked;
pub use asked::FollowAsked;
mod follow_rows;
use follow_rows::{FollowColumns, follow_from_row, told_from_row};
pub(super) use follow_rows::{call_off_chat_follows_on, follow_by_key, insert_on, open_follows_on};
mod kinds;

mod remote;

mod telling;
pub use telling::Judged;
#[cfg(test)]
pub(crate) use telling::prompt as news_prompt;
pub(super) use telling::tell_on;
mod told;
pub use told::{StackPlace, Told, ToldOf, ToldProblem};
