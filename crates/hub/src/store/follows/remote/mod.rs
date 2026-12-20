use std::collections::{HashMap, HashSet};

use protocol::model::{Follow, FollowId, FollowNews, FollowOf, PullRequestFollow, WaitRead, WorkspaceId};
use rusqlite::{OptionalExtension, params};

use super::{FollowColumns, OneValue, Store, StoreError, Told, follow_from_row, lock, text_of, told_from_row};
#[cfg(test)]
mod tests;

mod observations;
