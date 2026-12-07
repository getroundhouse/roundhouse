use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::model::{FileContents, FileVersion};

pub(super) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// As a read of a commit's file sends it.
pub(super) fn image(data: Vec<u8>) -> FileContents {
    FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(data), version: None }
}

/// As a read of a commit's file sends it.
pub(super) fn text(text: &str) -> FileContents {
    FileContents::Text { text: text.to_string(), version: None }
}

/// As a read of the worktree's file sends it, versioned by its bytes.
pub(super) fn from_the_worktree(contents: FileContents) -> FileContents {
    match contents {
        FileContents::Text { text, .. } => FileContents::Text { version: Some(FileVersion::of(text.as_bytes())), text },
        FileContents::Image { media_type, data, .. } => {
            FileContents::Image { version: Some(FileVersion::of(data.as_slice())), media_type, data }
        }
        other @ (FileContents::Video { .. }
        | FileContents::Binary
        | FileContents::TooBig { .. }
        | FileContents::Unknown) => other,
    }
}
