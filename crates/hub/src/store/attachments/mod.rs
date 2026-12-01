//! What a file is never changes once it's added. Its bytes are in a file of their own, which `attachment_files` keeps.

#[cfg(test)]
use super::{StoreError, lock};
#[cfg(test)]
use protocol::model::SessionId;
#[cfg(test)]
use rusqlite::params;

#[cfg(test)]
mod tests;

mod attachment_rows;
pub use attachment_rows::AddedBy;
pub(super) use attachment_rows::{FileColumns, file_from_row, named_on};
