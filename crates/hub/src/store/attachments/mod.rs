//! What a file is never changes once it's added. Its bytes are in a file, which `attachment_files` keeps.

#[cfg(test)]
use protocol::model::SessionId;
#[cfg(test)]
use rusqlite::params;

#[cfg(test)]
use super::{StoreError, lock};

#[cfg(test)]
mod tests;

mod attachment_rows;
pub use attachment_rows::AddedBy;
pub(super) use attachment_rows::{FileColumns, add_on, file_from_row, named_on, required_attachment};
