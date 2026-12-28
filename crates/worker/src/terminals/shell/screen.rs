//! The reading end of a terminal's pictures, as one subscription on a hub's connection.

use protocol::client::ApiError;
use protocol::model::TerminalId;
use protocol::terminal::TerminalPicture;
use protocol::worker::terminals::ScreenChange;
use rrpc::{Admission, Change, Error, Feed, FeedSource};
use tokio::sync::{OwnedSemaphorePermit, mpsc};

use crate::terminals::running::not_running;

pub(in crate::terminals) enum Frame {
    /// The terminal makes no other until the permit is dropped.
    Picture(TerminalPicture, OwnedSemaphorePermit),
    Ended,
}

/// One picture and the end.
const QUEUED_FRAMES: usize = 2;

pub(crate) struct Screen {
    frames: mpsc::Receiver<Frame>,
    /// Of the frame on its way.
    room: Option<OwnedSemaphorePermit>,
    ended: bool,
    through: u64,
}

impl Screen {
    pub(in crate::terminals) fn new() -> (mpsc::Sender<Frame>, Self) {
        let (sending, frames) = mpsc::channel(QUEUED_FRAMES);
        (sending, Self { frames, room: None, ended: false, through: 0 })
    }

    pub(crate) async fn feed(
        mut self,
        terminal: &TerminalId,
    ) -> Admission<Feed<TerminalPicture, ScreenChange>, ApiError> {
        let Ok(Change::Value { value: ScreenChange::Picture(first), through }) = self.next().await else {
            return Admission::Refused(not_running(terminal));
        };
        Admission::Accepted(Feed::new(first, through).follow(self))
    }
}

impl FeedSource<ScreenChange> for Screen {
    /// Asked for only once the frame before has been written, so the terminal makes the next from what it shows then.
    async fn next(&mut self) -> rrpc::Result<Change<ScreenChange>> {
        if self.ended {
            return std::future::pending().await;
        }
        self.room = None;
        // Closed with no end once another reader has taken its place.
        let value = match self.frames.recv().await.ok_or(Error::Unavailable)? {
            Frame::Picture(picture, room) => {
                self.room = Some(room);
                ScreenChange::Picture(picture)
            }
            Frame::Ended => {
                self.ended = true;
                ScreenChange::Ended
            }
        };
        self.through += 1;
        Ok(Change::Value { value, through: self.through })
    }
}
