use std::io;
use std::num::NonZeroU32;

use client_core::Hub;
use protocol::client::attachments::AttachmentReadRange;
use protocol::client::files::WorkspaceFileReadRange;
use protocol::model::{AttachmentId, MAX_RANGE_BYTES, SessionId, WorkspaceId};
use video::{About, Fetch, OpenError, Part, Parts, WebmVideo};

/// How much of the file each read asks for, so the first frame comes after a quarter of a second's reading of a
/// screen's recording, rather than a second's.
const PART_BYTES: NonZeroU32 = NonZeroU32::new(MAX_RANGE_BYTES / 4).unwrap();
/// As many as a WebM's reader goes back and forth over as it opens one, its start and its index at the end, and a few
/// seconds of frames.
const KEPT: usize = 16;
/// More than one, so VP9 decodes on several threads, and few, since a chat can play several at once.
const THREADS: NonZeroU32 = NonZeroU32::new(2).unwrap();

#[derive(Clone)]
pub enum VideoSource {
    /// The copy the hub kept of one an agent's text pointed to.
    Kept { hub: Hub, session: SessionId, id: AttachmentId },
    /// One in a workspace's worktree, as it is now.
    Worktree { hub: Hub, workspace: WorkspaceId, path: String },
}

impl VideoSource {
    /// It waits on the hub, so it's for a thread that can wait.
    pub(super) fn open(&self) -> Result<WebmVideo<Parts<VideoSource>>, OpenError> {
        let parts = self.parts().map_err(|e| OpenError::Read(e.into()))?;
        WebmVideo::open(parts, THREADS)
    }

    /// If it's an MP4 or a QuickTime file, which the app doesn't play. It waits on the hub, so it's for a background
    /// thread.
    pub fn about(&self) -> io::Result<About> {
        video::about(&mut self.parts()?)
    }

    /// Failing if it changes as it's read.
    pub fn copy_to(&self, to: &mut impl io::Write) -> io::Result<u64> {
        io::copy(&mut self.parts()?, to)
    }

    fn parts(&self) -> io::Result<Parts<VideoSource>> {
        Parts::new(self.clone(), PART_BYTES, KEPT)
    }
}

impl Fetch for VideoSource {
    fn fetch(&mut self, start: u64, length: u32) -> io::Result<Part> {
        let read = match self {
            VideoSource::Kept { hub, session, id } => {
                hub.call(AttachmentReadRange { session_id: session.clone(), id: id.clone(), start, length })
            }
            VideoSource::Worktree { hub, workspace, path } => {
                hub.call(WorkspaceFileReadRange { id: workspace.clone(), path: path.clone(), start, length })
            }
        };
        let range = read.map_err(io::Error::other)?;
        Ok(Part { data: range.data.into_vec(), file_bytes: range.file_bytes })
    }
}
