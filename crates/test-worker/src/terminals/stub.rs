use protocol::client::{ApiError, ErrorCode};
use protocol::terminal::{
    TerminalBoundsReply, TerminalFitReply, TerminalPicture, TerminalRowsReply, TerminalTextReply,
};
use protocol::worker::terminals::{TerminalBounds, TerminalFit, TerminalRows, TerminalText};

use super::TerminalShows;

/// It runs, and shows nothing.
pub(crate) struct Terminal;

/// Never made.
pub(crate) enum Screen {}

fn unsupported<T>() -> Result<T, ApiError> {
    Err(ApiError::new(ErrorCode::Unsupported, "test-worker was built without the `terminals` feature"))
}

#[expect(clippy::unused_self, reason = "it takes the calls that a drawn terminal does")]
impl Terminal {
    pub(super) fn new(_: &TerminalShows) -> Self {
        Self
    }

    pub(super) fn write(&self, _: &[u8]) -> Result<(), ApiError> {
        unsupported()
    }

    pub(super) fn show(&self, _: TerminalPicture) -> Result<(), ApiError> {
        unsupported()
    }

    pub(crate) fn screen(&self) -> Result<(TerminalPicture, Screen), ApiError> {
        unsupported()
    }

    pub(crate) fn fit(&self, _: &TerminalFit) -> Result<TerminalFitReply, ApiError> {
        unsupported()
    }

    pub(crate) fn rows(&self, _: &TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        unsupported()
    }

    pub(crate) fn bounds(&self, _: &TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        unsupported()
    }

    pub(crate) fn text(&self, _: &TerminalText) -> Result<TerminalTextReply, ApiError> {
        unsupported()
    }
}

impl Screen {
    pub(crate) fn sent(&mut self) -> u64 {
        match *self {}
    }

    pub(crate) async fn next(&mut self) -> Result<Option<TerminalPicture>, ApiError> {
        match *self {}
    }
}
