//! Closing a chat or archiving a workspace ends its waits, by the triggers in their migration.

#[cfg(test)]
use std::collections::HashSet;

#[cfg(test)]
use protocol::model::{Wait, WaitEnd, WaitEnded, WaitId};

use super::{OneValue, Store, StoreError, lock, text_of};

#[cfg(test)]
mod tests;

mod wait_rows;

mod remote;
use wait_rows::{WaitColumns, wait_from_row};
