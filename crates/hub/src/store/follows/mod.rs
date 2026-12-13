//! Closing a chat or archiving a workspace ends its follows, telling the agent of each told through the queue. A
//! trigger in their migration ends any left.

#[cfg(test)]
use std::collections::HashSet;

#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId};

use super::{OneValue, Store, StoreError, lock, text_of};

#[cfg(test)]
mod tests;

mod asked;
pub use asked::FollowAsked;
mod follow_rows;
pub(super) use follow_rows::call_off_chat_follows_on;
use follow_rows::{FollowColumns, follow_from_row, told_from_row};
mod kinds;

mod remote;

mod telling;
pub use telling::Judged;
#[cfg(test)]
pub(crate) use telling::prompt as news_prompt;
mod told;
pub use told::{StackPlace, Told, ToldOf, ToldProblem};
