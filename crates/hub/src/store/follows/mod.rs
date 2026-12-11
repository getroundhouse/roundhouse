//! Closing a chat or archiving a workspace ends its follows, by the triggers in their migration.

#[cfg(test)]
use std::collections::HashSet;

#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId};

use super::{OneValue, Store, StoreError, lock, text_of};

#[cfg(test)]
mod tests;

mod follow_rows;

mod remote;
use follow_rows::{FollowColumns, follow_from_row};
