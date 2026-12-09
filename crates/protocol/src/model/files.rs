use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::attachment::{AttachmentBytes, MediaType};
use crate::client::{ApiError, ErrorCode};
use crate::model::FileVersion;

/// Files tracked, new or ignored, and the folders whose files are only listed once someone asks, since one such as
/// `target` or `node_modules` can hold hundreds of thousands.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct WorktreeFiles {
    /// In order.
    pub paths: Vec<String>,
    /// In order. Reading one lists what's directly in it.
    #[serde(default)]
    pub folders: Vec<String>,
    pub truncated: bool,
}

/// A read of a worktree's file gives a text or an image the version a summary of the worktree's changes gives the
/// bytes it read, so a client tells whether what it shows is what the summary lists. It's `None` from a worker from
/// before the field, for a file reached through a link, whose version a summary gives as the link's, and from a read
/// of a commit's file. A video has none, since its bytes aren't read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileContents {
    /// Bytes that aren't UTF-8 are replaced.
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<FileVersion>,
    },
    /// By what its bytes start with rather than by its name. It's sent up to a bigger size than text, since it can't be
    /// shown in part.
    Image {
        media_type: MediaType,
        data: AttachmentBytes,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<FileVersion>,
    },
    /// With none of its bytes, which a player reads with `WorkspaceFileReadRange`.
    Video { media_type: MediaType, bytes: u64 },
    /// By a NUL byte near its start, as git decides.
    Binary,
    /// Bigger than a client is sent.
    TooBig { bytes: u64 },
    #[serde(other)]
    Unknown,
}

impl FileContents {
    pub fn version(&self) -> Option<&FileVersion> {
        match self {
            FileContents::Text { version, .. } | FileContents::Image { version, .. } => version.as_ref(),
            FileContents::Video { .. } | FileContents::Binary | FileContents::TooBig { .. } | FileContents::Unknown => {
                None
            }
        }
    }
}

/// The most text a read sends whole, and a save may make a file: about a hundred thousand lines, more than anyone reads
/// in a viewer, and small enough to send at once. A bigger file is sent as [`FileContents::TooBig`].
pub const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;

/// A few seconds of a screen's recording, so a player starts soon after it asks, and one reply stays far under what a
/// frame can carry.
pub const MAX_RANGE_BYTES: u32 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRange {
    start: u64,
    length: u32,
}

impl ByteRange {
    pub fn new(start: u64, length: u32) -> Result<Self, ApiError> {
        if length == 0 || length > MAX_RANGE_BYTES {
            let message = format!("a read of part of a file takes 1 to {MAX_RANGE_BYTES} bytes, not {length}");
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        Ok(Self { start, length })
    }

    pub fn start(self) -> u64 {
        self.start
    }

    pub fn length(self) -> u32 {
        self.length
    }

    pub fn within(self, file_bytes: u64) -> Range<u64> {
        self.start.min(file_bytes)..self.start.saturating_add(u64::from(self.length)).min(file_bytes)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileRange {
    pub start: u64,
    pub data: AttachmentBytes,
    /// The whole file's, so a reader knows where it ends, and that it changed when this does.
    pub file_bytes: u64,
}

/// A file as a commit held it, opened to be read a page of lines at a time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileOpened {
    Text(OpenedText),
    /// By what it starts with. `WorkspaceFileReadAt` reads it whole.
    NotText,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenedText {
    pub bytes: u64,
    /// A last one without a line ending included.
    pub lines: u32,
    /// Page `n` is lines `n * page_lines + 1` to `(n + 1) * page_lines`, numbered from 1, and the last page has what's
    /// left.
    pub page_lines: u32,
    /// As many pages as fit in one reply, with no line cut short, when the file is small enough. Otherwise none.
    #[serde(default)]
    pub pages: Vec<FilePage>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct FilePages {
    pub pages: Vec<FilePage>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FilePage {
    /// From 0.
    pub index: u32,
    pub lines: Vec<PageLine>,
}

/// Without its line ending.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PageLine {
    /// Bytes that aren't UTF-8 are replaced.
    pub text: String,
    /// The whole line's bytes, when it's too long to be sent whole and `text` is its start, cut where a character
    /// ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::{ByteRange, FileContents, MAX_RANGE_BYTES};
    use crate::attachment::{AttachmentBytes, MediaType};
    use crate::client::ErrorCode;

    #[test]
    fn a_read_of_part_of_a_file_gets_what_the_file_has_of_it() {
        let refused = |length| ByteRange::new(0, length).unwrap_err().code;

        assert_eq!(ByteRange::new(4, 8).unwrap().within(100), 4..12);
        assert_eq!(ByteRange::new(96, 8).unwrap().within(100), 96..100, "up to the end");
        assert_eq!(ByteRange::new(200, 8).unwrap().within(100), 100..100, "past the end");
        assert_eq!(ByteRange::new(u64::MAX, MAX_RANGE_BYTES).unwrap().within(u64::MAX), u64::MAX..u64::MAX);
        assert_eq!(refused(0), ErrorCode::InvalidRequest);
        assert_eq!(refused(MAX_RANGE_BYTES + 1), ErrorCode::InvalidRequest);
    }

    #[test]
    fn contents_of_a_kind_this_build_doesn_t_know_read_as_unknown() {
        let text: FileContents = serde_json::from_str(r#"{"kind":"text","text":"one"}"#).unwrap();
        let newer: FileContents = serde_json::from_str(r#"{"kind":"audio","media_type":"audio/ogg"}"#).unwrap();

        assert_eq!(text, FileContents::Text { text: "one".to_string(), version: None });
        assert_eq!(newer, FileContents::Unknown);
    }

    #[test]
    fn an_image_travels_as_its_kind_and_its_bytes_in_base64() {
        let data = AttachmentBytes::new(b"\x89PNG".to_vec());
        let image = FileContents::Image { media_type: MediaType::Png, data, version: None };

        let sent = serde_json::to_value(&image).unwrap();

        assert_eq!(sent, serde_json::json!({"kind": "image", "media_type": "image/png", "data": "iVBORw=="}));
        assert_eq!(serde_json::from_value::<FileContents>(sent).unwrap(), image);
    }
}
