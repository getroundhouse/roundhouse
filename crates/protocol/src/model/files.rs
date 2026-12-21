use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::attachment::{AttachmentBytes, MediaType};
use crate::client::{ApiError, ClientResponse, ErrorCode};
use crate::model::FileVersion;
use crate::worker::WorkerResponse;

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

/// Only opening a file explicitly can name one outside the worktree. Keep the string form for a worktree path so
/// earlier clients and automatic reads (such as pictures in Markdown) stay confined, even on a Windows worker.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum FilePath {
    Worktree(String),
    Outside { absolute: String },
}

impl FilePath {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Worktree(path) | Self::Outside { absolute: path } => path,
        }
    }
}

impl From<&str> for FilePath {
    fn from(path: &str) -> Self {
        Self::Worktree(path.to_string())
    }
}

/// A read of a worktree's file gives a text or an image the version a summary of the worktree's changes gives the
/// bytes it read, so a client tells whether what it shows is what the summary lists. It's `None` from a worker from
/// before the field, for a file reached through a link, whose version a summary gives as the link's, and for files
/// outside the worktree or read from a commit. A video has none, since its bytes aren't read.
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

/// A worktree's file as a read of it gives it. On the wire it's the keys of `contents`, with `ignored` beside `kind`
/// only when it's true, so a peer from before the key reads the contents it always has.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WorktreeFile {
    #[serde(flatten)]
    pub contents: FileContents,
    /// Git ignores it, as a list of the worktree's files has it: a file git tracks isn't, whatever pattern its name
    /// matches. `false` from a worker from before the key, and from one that couldn't ask git.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignored: bool,
}

impl From<FileContents> for WorktreeFile {
    fn from(contents: FileContents) -> Self {
        Self { contents, ignored: false }
    }
}

/// Contents that say nothing of the worktree, such as a commit's file, are named on a shared stream as a worktree's
/// file is, since both replies had that name before they differed.
impl crate::client::Reply for FileContents {
    fn tagged(self) -> ClientResponse {
        ClientResponse::FileContents(self.into())
    }

    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FileContents(file) = response else { return Err(response) };
        Ok(file.contents)
    }
}

impl crate::worker::Reply for FileContents {
    fn tagged(self) -> WorkerResponse {
        WorkerResponse::FileContents(self.into())
    }

    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FileContents(file) = response else { return Err(response) };
        Ok(file.contents)
    }
}

/// The most text a read sends whole, and a save may make a file: about a hundred thousand lines, more than anyone reads
/// in a viewer, and small enough to send at once. A bigger file is sent as [`FileContents::TooBig`].
pub const MAX_TEXT_BYTES: u64 = 6 * 1024 * 1024;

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
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::{ByteRange, FileContents, MAX_RANGE_BYTES, WorktreeFile};
    use crate::attachment::{AttachmentBytes, MediaType};
    use crate::client::{ClientResponse, ErrorCode};
    use crate::model::FileVersion;
    use crate::worker::WorkerResponse;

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

    #[test]
    fn a_worktree_s_file_with_no_word_of_ignoring_isn_t_ignored_whatever_its_kind() {
        let read = |sent: &str| serde_json::from_str::<WorktreeFile>(sent).unwrap();

        assert_eq!(
            read(r#"{"kind":"text","text":"one"}"#),
            FileContents::Text { text: "one".into(), version: None }.into()
        );
        assert_eq!(read(r#"{"kind":"binary"}"#), WorktreeFile { contents: FileContents::Binary, ignored: false });
        let newer = read(r#"{"kind":"audio","media_type":"audio/ogg","ignored":true}"#);
        assert_eq!(newer, WorktreeFile { contents: FileContents::Unknown, ignored: true });
    }

    #[test]
    fn contents_alone_are_a_reply_of_the_name_a_worktree_s_file_has() {
        let contents = FileContents::TooBig { bytes: 9 };
        let ignored = WorktreeFile { contents: contents.clone(), ignored: true };

        let client = crate::client::Reply::tagged(contents.clone());
        let worker = crate::worker::Reply::tagged(contents.clone());

        assert_eq!(serde_json::to_string(&client).unwrap(), r#"{"result":"file_contents","kind":"too_big","bytes":9}"#);
        assert_eq!(serde_json::to_string(&worker).unwrap(), r#"{"result":"file_contents","kind":"too_big","bytes":9}"#);
        assert_eq!(crate::client::Reply::read(ClientResponse::FileContents(ignored.clone())), Ok(contents.clone()));
        assert_eq!(crate::worker::Reply::read(WorkerResponse::FileContents(ignored)), Ok(contents));
        assert!(<FileContents as crate::client::Reply>::read(ClientResponse::Ok).is_err());
        assert!(<FileContents as crate::worker::Reply>::read(WorkerResponse::Ok).is_err());
    }

    fn any_contents() -> impl Strategy<Value = FileContents> {
        let version = || proptest::option::of(any::<Vec<u8>>().prop_map(|bytes| FileVersion::of(&bytes)));
        let image = prop_oneof![Just(MediaType::Png), Just(MediaType::Jpeg), Just(MediaType::Svg)];
        prop_oneof![
            (".*", version()).prop_map(|(text, version)| FileContents::Text { text, version }),
            (image, any::<Vec<u8>>(), version()).prop_map(|(media_type, data, version)| {
                FileContents::Image { media_type, data: AttachmentBytes::new(data), version }
            }),
            any::<u64>().prop_map(|bytes| FileContents::Video { media_type: MediaType::Webm, bytes }),
            Just(FileContents::Binary),
            any::<u64>().prop_map(|bytes| FileContents::TooBig { bytes }),
            Just(FileContents::Unknown),
        ]
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn a_worktree_s_file_reads_back_as_itself_and_as_its_contents_to_a_peer_from_before(
            contents in any_contents(),
            ignored: bool,
        ) {
            let file = WorktreeFile { contents: contents.clone(), ignored };

            let sent = serde_json::to_string(&file).unwrap();
            let client = serde_json::to_string(&ClientResponse::FileContents(file.clone())).unwrap();
            let worker = serde_json::to_string(&WorkerResponse::FileContents(file.clone())).unwrap();

            if !ignored {
                prop_assert_eq!(&sent, &serde_json::to_string(&contents).unwrap());
            }
            prop_assert_eq!(&serde_json::from_str::<WorktreeFile>(&sent).unwrap(), &file);
            prop_assert_eq!(serde_json::from_str::<FileContents>(&sent).unwrap(), contents);
            let read: ClientResponse = serde_json::from_str(&client).unwrap();
            prop_assert_eq!(read, ClientResponse::FileContents(file.clone()));
            let read: WorkerResponse = serde_json::from_str(&worker).unwrap();
            prop_assert_eq!(read, WorkerResponse::FileContents(file));
        }
    }
}
