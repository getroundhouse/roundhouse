use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::terminal::{
    PictureSending, TerminalBoundsReply, TerminalFitReply, TerminalPicture, TerminalRowsReply, TerminalTextReply,
};
use protocol::worker::terminals::{TerminalBounds, TerminalFit, TerminalRows, TerminalText};
use terminal_state::{Mirror, MirrorError};
use tokio::sync::watch;

use super::TerminalShows;

pub(crate) struct Terminal {
    drawn: Arc<Mutex<TerminalShows>>,
    /// Goes with the terminal, which ends its readers. A picture is one a test has them shown.
    changed: watch::Sender<Option<TerminalPicture>>,
}

impl Terminal {
    pub(super) fn new(shows: &TerminalShows) -> Self {
        Self { drawn: Arc::new(Mutex::new(shows.clone())), changed: watch::Sender::new(None) }
    }

    #[expect(clippy::unnecessary_wraps, reason = "the stand-in without Ghostty refuses it")]
    pub(super) fn write(&self, bytes: &[u8]) -> Result<(), ApiError> {
        self.drawn.lock().bytes.extend_from_slice(bytes);
        self.changed.send_replace(None);
        Ok(())
    }

    #[expect(clippy::unnecessary_wraps, reason = "the stand-in without Ghostty refuses it")]
    pub(super) fn show(&self, picture: TerminalPicture) -> Result<(), ApiError> {
        self.changed.send_replace(Some(picture));
        Ok(())
    }

    pub(crate) fn screen(&self) -> Result<(TerminalPicture, Screen), ApiError> {
        let changed = self.changed.subscribe();
        let mut screen = Screen { drawn: self.drawn.clone(), changed, sending: PictureSending::default(), sent: 0 };
        let first = screen.changes()?.ok_or_else(|| ApiError::new(ErrorCode::Internal, "a new reader has nothing"))?;
        Ok((first, screen))
    }

    pub(crate) fn fit(&self, fit: &TerminalFit) -> Result<TerminalFitReply, ApiError> {
        let mut drawn = self.drawn.lock();
        let mut mirror = mirror(&drawn)?;
        let tracked = mirror.track(fit.numbering, &fit.keep).map_err(|e| failed(&e))?;
        mirror.resize(fit.size).map_err(|e| failed(&e))?;
        drawn.size = fit.size;
        self.changed.send_replace(None);
        mirror.tracked(&tracked).map_err(|e| failed(&e))
    }

    pub(crate) fn rows(&self, rows: &TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        mirror(&self.drawn.lock())?.history_rows(rows.numbering, rows.from, rows.count).map_err(|e| failed(&e))
    }

    pub(crate) fn bounds(&self, bounds: &TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        mirror(&self.drawn.lock())?.bounds(bounds.numbering, bounds.at, bounds.of).map_err(|e| failed(&e))
    }

    pub(crate) fn text(&self, text: &TerminalText) -> Result<TerminalTextReply, ApiError> {
        mirror(&self.drawn.lock())?.text(text.numbering, text.range, text.rectangle).map_err(|e| failed(&e))
    }
}

/// What one reader has been sent.
pub(crate) struct Screen {
    drawn: Arc<Mutex<TerminalShows>>,
    changed: watch::Receiver<Option<TerminalPicture>>,
    sending: PictureSending,
    sent: u64,
}

impl Screen {
    /// Counts one more.
    pub(crate) fn sent(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    /// `None` once the terminal has ended.
    pub(crate) async fn next(&mut self) -> Result<Option<TerminalPicture>, ApiError> {
        loop {
            if let Some(picture) = self.changes()? {
                return Ok(Some(picture));
            }
            if self.changed.changed().await.is_err() {
                return Ok(None);
            }
            if let Some(picture) = self.changed.borrow_and_update().clone() {
                return Ok(Some(picture));
            }
        }
    }

    fn changes(&mut self) -> Result<Option<TerminalPicture>, ApiError> {
        if self.sending.sending() {
            return Ok(self.sending.rest());
        }
        let mut mirror = mirror(&self.drawn.lock())?;
        let shown = mirror.shown().map_err(|e| failed(&e))?;
        Ok(self.sending.next(shown, |number| mirror.history_row(number)))
    }
}

fn mirror(drawn: &TerminalShows) -> Result<Mirror, ApiError> {
    let mut mirror = Mirror::new(drawn.size).map_err(|e| failed(&e))?;
    mirror.write(&drawn.bytes);
    Ok(mirror)
}

fn failed(e: &MirrorError) -> ApiError {
    ApiError::new(ErrorCode::Internal, format!("stand-in terminal error: {e}"))
}
