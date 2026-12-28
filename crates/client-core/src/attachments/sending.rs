use std::io::ErrorKind;
use std::path::Path;

use protocol::attachment::{Attachment, AttachmentProblem, MAX_FILE_BYTES, MediaType, describe_size, file_name};

use crate::client::{ClientError, new_attachment_id};

/// Shown by its ID before and after it's recorded. Sent again under the same ID, it isn't added twice.
#[derive(Clone)]
pub struct FileToSend {
    pub attachment: Attachment,
    pub data: Vec<u8>,
}

/// Shows only the length of its bytes, which would otherwise be megabytes of numbers.
impl std::fmt::Debug for FileToSend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileToSend").field("attachment", &self.attachment).field("bytes", &self.data.len()).finish()
    }
}

impl FileToSend {
    pub fn checked(name: &str, media_type: MediaType, data: Vec<u8>) -> std::result::Result<Self, NotAttached> {
        let name = file_name(name);
        if let Err(problem) = media_type.check(&data) {
            let why = match problem {
                AttachmentProblem::Empty => "Empty file".to_string(),
                AttachmentProblem::TooLarge { limit_bytes } => format!("Over {}", describe_size(limit_bytes)),
                AttachmentProblem::Unsupported => "Unsupported file type".to_string(),
                AttachmentProblem::NotWhatItSays { .. } => "File type doesn’t match".to_string(),
            };
            return Err(NotAttached { name, why });
        }
        let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
        Ok(Self { attachment: Attachment { id: new_attachment_id(), name, media_type, size_bytes }, data })
    }

    /// Reads the file at `path` as the kind its bytes say it is. Its size is checked before it's read, so something
    /// huge isn't read first.
    pub fn read(path: &Path) -> std::result::Result<Self, NotAttached> {
        let name = file_name(&path.to_string_lossy());
        let refused = |why: String| NotAttached { name: name.clone(), why };
        let unreadable = |error: std::io::Error| {
            if error.kind() == ErrorKind::NotFound {
                refused("File not found".to_string())
            } else if error.kind() == ErrorKind::PermissionDenied {
                refused("Permission denied".to_string())
            } else {
                refused(error.to_string())
            }
        };
        let metadata = std::fs::metadata(path).map_err(unreadable)?;
        if metadata.is_dir() {
            return Err(refused("Folders can’t be attached".to_string()));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(refused(format!("Over {}", describe_size(MAX_FILE_BYTES))));
        }
        let data = std::fs::read(path).map_err(unreadable)?;
        Self::checked(&name, MediaType::sniff(&data), data)
    }

    /// A hub refuses a kind it doesn't know, such as a newer one, so the file is tried again as `Other`, which every
    /// hub that takes files takes.
    pub(crate) fn give<T>(&self, add: impl Fn(MediaType) -> Result<T, ClientError>) -> Result<T, ClientError> {
        let kind = self.attachment.media_type;
        match add(kind) {
            Err(e) if e.is_unsupported() && kind != MediaType::Other => add(MediaType::Other),
            added => added,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAttached {
    pub name: String,
    pub why: String,
}

impl std::fmt::Display for NotAttached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Couldn't attach {}: {}", self.name, self.why)
    }
}

impl std::error::Error for NotAttached {}
