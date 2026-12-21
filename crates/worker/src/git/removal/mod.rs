//! A worktree is moved aside and deleted once git has forgotten it, since a build's output can take seconds to delete.
//! One that can't be moved is refused, since git forgets a worktree even when deleting it stops part way.

#[cfg(test)]
use std::fs::File;
#[cfg(test)]
use std::path::{Path, PathBuf};

#[cfg(test)]
use protocol::client::{ApiError, ErrorCode};

#[cfg(test)]
use super::status;
#[cfg(test)]
use crate::deleting::Deleter;

#[cfg(test)]
mod tests;

mod deleting;
mod forgotten;
mod missing;
pub use deleting::remove_workspace;
#[cfg(test)]
pub(crate) use deleting::{DELETING, LOCK};
#[cfg(test)]
use deleting::{Force, forget, remove_workspace_with};
pub(super) use deleting::{locked_part_made, remove_part_made};
pub use missing::archive_status;
