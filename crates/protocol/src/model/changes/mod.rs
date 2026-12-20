//! A worker works out what a worktree changes from git without taking a patch, and reads one file's diff apart.

mod diff;
mod files;
mod summary;
#[cfg(test)]
mod tests;

pub use diff::{FileDiff, FileDiffBody, MOST_PATCH_PAGE_BYTES};
pub use files::{ChangeStatus, ChangedFile, ChangedFileAt, FileVersion, LineCounts, Versioning};
pub use summary::{ChangeSummary, ChangedFilesPage, MOST_FILES_LISTED};
