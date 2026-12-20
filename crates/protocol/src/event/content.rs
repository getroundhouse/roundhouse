use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::model::ToolUseId;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
        /// The raw line doesn't say which images the worker kept or why it skipped one. Carry both over when
        /// building an event again from its raw line.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<LinkedImage>,
        /// Older readers expect an attachment for every entry in `images`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped_images: Vec<SkippedImage>,
    },
    Thinking {
        text: String,
    },
    /// A current adapter's call. Its native input is kept only in the event's raw line.
    Call {
        id: ToolUseId,
        call: crate::capability::calls::Call,
    },
    CallResult {
        tool_use_id: ToolUseId,
        output: crate::capability::calls::CallOutput,
        /// A client shows what went wrong only from an output that's words, such as what a command printed, or
        /// `Words`. One that failed with any other output says only that it failed.
        is_error: bool,
        /// Its adapter says so, since only it can tell a denial from any other failure. It's said here rather than on
        /// the approval's record, since a subagent's work has no way back to the request. A request a stop cancelled
        /// isn't a denial. *Unconfirmed:* that it's said here.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        denied: Option<Denied>,
        /// Images that came back beside what the call did, such as a screenshot a command made. An image the call is
        /// about, as a read of one is, is its output instead.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Attachment>,
    },
    Image {
        media_type: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

impl ContentBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into(), images: Vec::new(), skipped_images: Vec::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SkippedImage {
    pub address: String,
    /// The filename and reason as the worker saw them when the reply came.
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Denied {
    /// `None` where the person said nothing, and the agent was told in its adapter's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// The attachment's kind says whether it's an image or a video.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkedImage {
    /// As the text's Markdown gives it, before any decoding.
    #[n(1)]
    pub address: String,
    #[n(2)]
    pub attachment: Attachment,
}

impl LinkedImage {
    /// Every image in Markdown, whether it gives its address or refers to one, starts with `![`.
    pub fn might_have(text: &str) -> bool {
        text.contains("![")
    }

    /// The path an image's address names, decoded, which a worker reads it from to keep a copy, and the file tab reads
    /// from beside the file. `None` if it's somewhere else, such as on the web or a `data:` URL, which a client draws
    /// from the text.
    pub fn path(address: &str) -> Option<String> {
        if address.starts_with("data:") {
            return None;
        }
        let path = match address.strip_prefix("file:") {
            Some(rest) => {
                let path = crate::markdown_path::worker_file(rest)?;
                path.strip_prefix('/').filter(|path| crate::markdown_path::drive_path(path)).unwrap_or(path)
            }
            None => address,
        };
        if path.is_empty() || path.contains("://") || path.starts_with("//") {
            return None;
        }
        Some(crate::markdown_path::decoded(path))
    }
}
