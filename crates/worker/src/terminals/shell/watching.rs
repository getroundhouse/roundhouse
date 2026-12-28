//! Pictures of what a terminal shows, made while a hub reads them, one frame on its way at a time. Under a flood
//! the hub is sent the newest of what the terminal shows whenever there's room, rather than all that came between.

use std::sync::Arc;
use std::time::Duration;

use protocol::model::TerminalId;
use protocol::terminal::{PictureSending, TerminalPicture};
use terminal_state::Mirror;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::Instant;
use tracing::warn;

use super::screen::Frame;

/// About 60 a second. A change to a terminal that has been still for longer, such as a key's echo, goes at once.
const PICTURE_EVERY: Duration = Duration::from_millis(16);
/// How many times as long as the last picture took to make the next waits at least, so pictures take at most about a
/// tenth of the terminal's thread, and the rest goes to taking in what its program writes.
const PICTURE_SHARE: u32 = 10;
/// The longest a picture's share makes the next wait, so one that took long, as on a thread made to wait for a core,
/// holds the next back only so long.
const SHARE_AT_MOST: Duration = Duration::from_millis(500);
/// For a program that asked for its output to be shown all at once, as Ghostty holds its own drawing back.
const SYNCHRONIZED_AT_MOST: Duration = Duration::from_secs(1);

pub(super) struct Watching {
    terminal: TerminalId,
    reader: Option<Reader>,
    sending: PictureSending,
    changed: bool,
    began: Option<Instant>,
    took: Duration,
    synchronized: Option<Instant>,
}

struct Reader {
    frames: mpsc::Sender<Frame>,
    /// Room for the one frame that can be on its way.
    room: Arc<Semaphore>,
}

impl Watching {
    pub(super) fn new(terminal: TerminalId) -> Self {
        let (sending, began, took, synchronized) = (PictureSending::default(), None, Duration::ZERO, None);
        Self { terminal, reader: None, sending, changed: false, began, took, synchronized }
    }

    /// Read through `frames` from now, with a whole picture first.
    pub(super) fn watch(&mut self, frames: mpsc::Sender<Frame>) {
        self.reader = Some(Reader { frames, room: Arc::new(Semaphore::new(1)) });
        self.sending.reset();
        self.changed = true;
    }

    /// The shell has ended, and nothing more is sent.
    pub(super) fn ended(&mut self) {
        if let Some(reader) = self.reader.take() {
            // An error only means nothing reads it now.
            let _ = reader.frames.try_send(Frame::Ended);
        }
    }

    pub(super) fn changed(&mut self, mirror: &Mirror) {
        self.changed = true;
        self.synchronized = mirror.synchronized().then(|| self.synchronized.unwrap_or_else(Instant::now));
    }

    /// When the next frame is due, if one may be: the rest of a picture at once, and a new one once it's paced, and
    /// the program isn't holding it back.
    pub(super) fn due(&self) -> Option<Instant> {
        self.reader.as_ref().filter(|reader| !reader.frames.is_closed())?;
        let now = Instant::now();
        if self.sending.sending() {
            return Some(now);
        }
        if !self.changed {
            return None;
        }
        let paced = self.began.map(|began| began + PICTURE_EVERY.max((self.took * PICTURE_SHARE).min(SHARE_AT_MOST)));
        let held = self.synchronized.map(|since| since + SYNCHRONIZED_AT_MOST);
        Some(paced.into_iter().chain(held).fold(now, Instant::max))
    }

    /// `None` while nothing reads it.
    pub(super) fn room(&self) -> Option<Arc<Semaphore>> {
        self.reader.as_ref().map(|reader| reader.room.clone())
    }

    /// Sends the next frame, if the hub lacks anything, with the room it takes up until it has been written.
    pub(super) fn send(&mut self, mirror: &mut Mirror, room: OwnedSemaphorePermit) {
        let picture = self.sending.rest().or_else(|| self.begin(mirror));
        let (Some(picture), Some(reader)) = (picture, &self.reader) else { return };
        if reader.frames.try_send(Frame::Picture(picture, room)).is_err() {
            self.reader = None;
        }
    }

    /// A new picture's first frame, of what the terminal shows now, if the hub lacks any of it.
    fn begin(&mut self, mirror: &mut Mirror) -> Option<TerminalPicture> {
        self.changed = false;
        let began = Instant::now();
        let picture = match mirror.shown() {
            Ok(now) => self.sending.next(now, |number| mirror.history_row(number)),
            Err(e) => {
                warn!(
                    name: "terminal.picture_failed",
                    terminal = %self.terminal,
                    error = %e,
                    "Couldn't say what a terminal shows"
                );
                None
            }
        };
        (self.began, self.took) = (Some(began), began.elapsed());
        picture
    }
}
