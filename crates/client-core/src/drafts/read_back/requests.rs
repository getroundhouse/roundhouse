use protocol::attachment::Attachment;

use super::super::FilesFor;
use crate::{ClientError, Connection, FileToSend};

#[derive(Debug)]
pub struct ReadBack(pub(super) Vec<(Attachment, Result<Vec<u8>, ClientError>)>);

#[derive(Debug)]
pub struct CameBack {
    pub files: Vec<FileToSend>,
    pub unread: Vec<NotReadBack>,
}

#[derive(Debug)]
pub struct NotReadBack {
    pub name: String,
    pub error: ClientError,
}

impl std::fmt::Display for NotReadBack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Couldn't bring back {}: {}", self.name, self.error)
    }
}

impl Connection {
    /// Blocks on reads that can be large, so it belongs on a background thread. Quitting doesn't wait for it, since the
    /// hub keeps the files anyway.
    pub(crate) fn read_back(&self, kept_for: &FilesFor, files: Vec<Attachment>) -> ReadBack {
        let read = files.into_iter().map(|file| {
            let data = match kept_for {
                FilesFor::Chat(chat) => self.attachment_read(chat, &file.id),
                FilesFor::NewWorkspace => self.new_workspace_draft_file_read(&file.id),
            };
            (file, data)
        });
        ReadBack(read.collect())
    }
}

impl ReadBack {
    pub(crate) fn cut_off(files: Vec<Attachment>) -> ReadBack {
        ReadBack(files.into_iter().map(|file| (file, Err(ClientError::Disconnected))).collect())
    }

    /// `None` for files no longer `waiting`, such as ones a change made elsewhere stopped naming, and for a read the
    /// connection cut off, since they're read again on the next connection.
    pub fn came_back(self, waiting: &[Attachment]) -> Option<CameBack> {
        let still_waiting = waiting.iter().map(|file| &file.id).eq(self.0.iter().map(|(file, _)| &file.id));
        let cut_off = |(_, data): &(Attachment, Result<Vec<u8>, ClientError>)| {
            matches!(data, Err(ClientError::Io(_) | ClientError::Disconnected))
        };
        if !still_waiting || self.0.iter().any(cut_off) {
            return None;
        }
        let (mut files, mut unread) = (Vec::new(), Vec::new());
        for (attachment, data) in self.0 {
            match data {
                Ok(data) => files.push(FileToSend { attachment, data }),
                Err(error) => unread.push(NotReadBack { name: attachment.name, error }),
            }
        }
        Some(CameBack { files, unread })
    }
}
