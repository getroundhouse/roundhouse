//! No session exists yet to add its files to, so they're kept apart from every session's.

#[cfg(test)]
use protocol::attachment::Attachment;
#[cfg(test)]
use protocol::model::{AttachmentId, NewWorkspaceDraft, NewWorkspaceDraftToKeep, Rev};

#[cfg(test)]
use super::{lock, now_ms};

#[cfg(test)]
mod tests;

mod draft_row;

pub(super) use draft_row::{new_workspace_draft, read_draft_file};
