//! An event only names its files, so reading a log stays light. The worker writes a prompt's files into the worktree
//! before the agent gets it, and the hub keeps only what the transcript draws. An image a tool sends back, or one the
//! agent's text points to, is the session's attachment too.

#[cfg(test)]
mod tests;

mod containers;
mod file;
pub use file::{
    Attachment, AttachmentBytes, AttachmentFile, AttachmentProblem, Bitmap, ImageKind, MAX_BYTES_PER_FRAME,
    MAX_FILE_BYTES, MAX_PER_PROMPT, MediaType, NewAttachment, describe_size, file_name,
};
