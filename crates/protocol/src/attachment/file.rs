use serde::{Deserialize, Serialize};

use super::containers;
use crate::model::AttachmentId;

/// The most a prompt can carry, as many files as most people would pick by hand.
pub const MAX_PER_PROMPT: usize = 10;

/// The largest file a session takes. A file travels to the hub, and on to the worker, in one frame, which has to stay
/// under [`crate::frame::MAX_FRAME_BYTES`] once it's base64.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// The most bytes of files a worker sends in one frame with what carries them, such as an event, a proposal or a start,
/// which leaves room under [`crate::frame::MAX_FRAME_BYTES`] for their base64 and the rest.
pub const MAX_BYTES_PER_FRAME: u64 = 128 * 1024 * 1024;

/// The kinds an agent can be given in a prompt, the transcript draws or plays, or a client opens in the system's
/// player. Anything else is `Other`, which an agent opens from the worktree.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaType {
    #[serde(rename = "image/png")]
    #[n(1)]
    Png,
    #[serde(rename = "image/jpeg")]
    #[n(2)]
    Jpeg,
    #[serde(rename = "image/gif")]
    #[n(3)]
    Gif,
    #[serde(rename = "image/webp")]
    #[n(4)]
    Webp,
    /// A drawing, which is text, so an agent is given it as text, and the transcript draws it where the agent's text
    /// points to it, as it does a bitmap.
    #[serde(rename = "image/svg+xml")]
    #[n(5)]
    Svg,
    #[serde(rename = "text/plain")]
    #[n(6)]
    Text,
    /// VP8 or VP9, which the app plays.
    #[serde(rename = "video/webm")]
    #[n(7)]
    Webm,
    #[serde(rename = "video/mp4")]
    #[n(8)]
    Mp4,
    #[serde(rename = "video/quicktime")]
    #[n(9)]
    Mov,
    #[serde(rename = "application/octet-stream")]
    #[n(10)]
    Other,
    #[serde(other)]
    #[n(11)]
    Unknown,
}

/// An image, by what it's drawn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKind {
    Bitmap(Bitmap),
    /// A drawing, drawn from its text.
    Svg,
}

/// An image made of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bitmap {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl MediaType {
    pub const fn mime(self) -> &'static str {
        match self {
            MediaType::Png => "image/png",
            MediaType::Jpeg => "image/jpeg",
            MediaType::Gif => "image/gif",
            MediaType::Webp => "image/webp",
            MediaType::Svg => "image/svg+xml",
            MediaType::Text => "text/plain",
            MediaType::Webm => "video/webm",
            MediaType::Mp4 => "video/mp4",
            MediaType::Mov => "video/quicktime",
            MediaType::Other | MediaType::Unknown => "application/octet-stream",
        }
    }

    /// What an image is drawn from, so each place that draws one matches only the kinds there are. `None` for what
    /// isn't an image.
    pub const fn image_kind(self) -> Option<ImageKind> {
        match self {
            MediaType::Png => Some(ImageKind::Bitmap(Bitmap::Png)),
            MediaType::Jpeg => Some(ImageKind::Bitmap(Bitmap::Jpeg)),
            MediaType::Gif => Some(ImageKind::Bitmap(Bitmap::Gif)),
            MediaType::Webp => Some(ImageKind::Bitmap(Bitmap::Webp)),
            MediaType::Svg => Some(ImageKind::Svg),
            MediaType::Text
            | MediaType::Webm
            | MediaType::Mp4
            | MediaType::Mov
            | MediaType::Other
            | MediaType::Unknown => None,
        }
    }

    /// An image the transcript draws, which the hub keeps.
    pub const fn is_image(self) -> bool {
        self.image_kind().is_some()
    }

    /// An image a model takes as an image. A drawing isn't, since a model takes it as the text it is.
    pub const fn bitmap(self) -> Option<Bitmap> {
        match self.image_kind() {
            Some(ImageKind::Bitmap(bitmap)) => Some(bitmap),
            Some(ImageKind::Svg) | None => None,
        }
    }

    pub const fn is_bitmap(self) -> bool {
        self.bitmap().is_some()
    }

    pub const fn is_video(self) -> bool {
        match self {
            MediaType::Webm | MediaType::Mp4 | MediaType::Mov => true,
            MediaType::Png
            | MediaType::Jpeg
            | MediaType::Gif
            | MediaType::Webp
            | MediaType::Svg
            | MediaType::Text
            | MediaType::Other
            | MediaType::Unknown => false,
        }
    }

    /// The hub keeps these.
    pub const fn is_shown_in_transcript(self) -> bool {
        self.is_image() || matches!(self, MediaType::Webm)
    }

    pub const fn is_text(self) -> bool {
        match self {
            MediaType::Text | MediaType::Svg => true,
            MediaType::Png
            | MediaType::Jpeg
            | MediaType::Gif
            | MediaType::Webp
            | MediaType::Webm
            | MediaType::Mp4
            | MediaType::Mov
            | MediaType::Other
            | MediaType::Unknown => false,
        }
    }

    /// Tells the type from what `bytes` start with rather than a file's name, which can say anything.
    pub fn sniff(bytes: &[u8]) -> MediaType {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            MediaType::Png
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            MediaType::Jpeg
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            MediaType::Gif
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            MediaType::Webp
        } else if let Some(video) = containers::video(bytes) {
            video
        } else if !bytes.contains(&0)
            && let Ok(text) = std::str::from_utf8(bytes)
        {
            if starts_svg(text) { MediaType::Svg } else { MediaType::Text }
        } else {
            MediaType::Other
        }
    }

    /// The hub refuses anything this refuses, and a client asks first so it can say so before sending.
    pub fn check(self, bytes: &[u8]) -> Result<(), AttachmentProblem> {
        if self == MediaType::Unknown {
            return Err(AttachmentProblem::Unsupported);
        }
        if bytes.is_empty() {
            return Err(AttachmentProblem::Empty);
        }
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
            return Err(AttachmentProblem::TooLarge { limit_bytes: MAX_FILE_BYTES });
        }
        let found = Self::sniff(bytes);
        if self == MediaType::Other || found == self {
            Ok(())
        } else {
            Err(AttachmentProblem::NotWhatItSays { said: self, found })
        }
    }
}

fn starts_svg(text: &str) -> bool {
    let mut rest = text.trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        let skipped = [("<?", "?>"), ("<!--", "-->"), ("<!", ">")]
            .iter()
            .find(|(open, _)| rest.starts_with(open))
            .and_then(|(open, close)| rest[open.len()..].find(close).map(|end| open.len() + end + close.len()));
        match skipped {
            Some(end) => rest = &rest[end..],
            None => break,
        }
    }
    rest.strip_prefix("<svg")
        .is_some_and(|after| after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/'))
}

/// Why a session won't take a file. The message is written for the person who chose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentProblem {
    /// A kind from a newer build, which this one doesn't know how to hand an agent.
    Unsupported,
    Empty,
    TooLarge {
        limit_bytes: u64,
    },
    /// The bytes are another type than the file says, which is refused so a file named `.png` that's really a JPEG
    /// can't reach the agent labelled as a PNG. Anything can go as `Other`.
    NotWhatItSays {
        said: MediaType,
        found: MediaType,
    },
}

impl std::fmt::Display for AttachmentProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AttachmentProblem::Unsupported => {
                f.write_str("the hub is older than the app, and doesn't know this kind of file")
            }
            AttachmentProblem::Empty => f.write_str("the file is empty"),
            AttachmentProblem::TooLarge { limit_bytes } => {
                write!(f, "a file can be at most {}", describe_size(*limit_bytes))
            }
            AttachmentProblem::NotWhatItSays { said, found } => {
                write!(f, "the file says it's {} but it's {}", said.mime(), found.mime())
            }
        }
    }
}

impl std::error::Error for AttachmentProblem {}

pub fn describe_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    if bytes >= MB {
        let tenths = (bytes * 10).div_ceil(MB);
        if tenths.is_multiple_of(10) {
            format!("{} MB", tenths / 10)
        } else {
            format!("{}.{} MB", tenths / 10, tenths % 10)
        }
    } else if bytes >= KB {
        format!("{} KB", bytes.div_ceil(KB))
    } else {
        format!("{bytes} bytes")
    }
}

/// An image's bytes are kept apart, and read with `AttachmentRead`.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    #[n(1)]
    pub id: AttachmentId,
    /// Without its folder.
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub media_type: MediaType,
    #[n(4)]
    pub size_bytes: u64,
}

crate::base64_bytes::base64_bytes!(
    /// An attachment's bytes.
    AttachmentBytes
);

impl AttachmentBytes {
    pub fn to_base64(&self) -> String {
        crate::base64_bytes::encode(self.as_slice())
    }

    /// `None` if it isn't base64.
    pub fn from_base64(text: &str) -> Option<Self> {
        crate::base64_bytes::decode(text).ok().map(Self::new)
    }
}

/// An image a tool sent the agent, which the worker sends beside the event that names it, under a new ID. Or an image
/// a prompt carried, for a call that reads it beside the prompt's words, such as one for a title.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewAttachment {
    #[n(1)]
    pub attachment: Attachment,
    #[n(2)]
    pub data: AttachmentBytes,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AttachmentFile {
    #[n(1)]
    pub attachment: Attachment,
    /// In full, so the agent can open it without knowing where it's running.
    #[n(2)]
    pub path: String,
}

/// The name to keep for a file: the last part of what a client sent, without control characters, and with any `"` made
/// a `'`, since the agent is given it in quotes. It's never empty, and never `.` or `..`, since the worker writes a
/// file by it, and at most 200 bytes, which leaves room for a number within the 255 a disk allows.
pub fn file_name(sent: &str) -> String {
    const MAX_BYTES: usize = 200;
    let last = sent.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name = String::new();
    for c in last.chars().filter(|c| !c.is_control()).map(|c| if c == '"' { '\'' } else { c }) {
        if name.len() + c.len_utf8() > MAX_BYTES {
            break;
        }
        name.push(c);
    }
    match name.trim() {
        "" | "." | ".." => "attachment".to_string(),
        name => name.to_string(),
    }
}
