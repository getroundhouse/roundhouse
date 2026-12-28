//! What the hub asks of what a terminal shows, answered on its thread between what its program writes.

use protocol::client::{ApiError, ErrorCode};
use protocol::terminal::{TerminalBoundsReply, TerminalRowsReply, TerminalTextReply};
use protocol::worker::terminals::{TerminalBounds, TerminalRows, TerminalText};
use terminal_state::{Mirror, MirrorError};
use tokio::sync::oneshot;

pub(in crate::terminals) enum Asked {
    Rows(TerminalRows, oneshot::Sender<Result<TerminalRowsReply, ApiError>>),
    Bounds(TerminalBounds, oneshot::Sender<Result<TerminalBoundsReply, ApiError>>),
    Text(TerminalText, oneshot::Sender<Result<Option<TerminalTextReply>, ApiError>>),
}

impl Asked {
    pub(super) fn answer(self, mirror: &mut Mirror) {
        match self {
            Self::Rows(asked, reply) => {
                let rows = mirror.history_rows(asked.numbering, asked.from, asked.count);
                let _ = reply.send(rows.map_err(|e| failed("reading the terminal's rows", &e)));
            }
            Self::Bounds(asked, reply) => {
                let bounds = mirror.bounds(asked.numbering, asked.at, asked.of);
                let _ = reply.send(bounds.map_err(|e| failed("finding where a word ends", &e)));
            }
            Self::Text(asked, reply) => {
                let _ = reply.send(text(mirror, &asked).map_err(|e| failed("copying the terminal's text", &e)));
            }
        }
    }
}

/// The mirror copies what's left of a range that has lost its first rows, which isn't what was selected.
fn text(mirror: &mut Mirror, asked: &TerminalText) -> Result<Option<TerminalTextReply>, MirrorError> {
    let kept = mirror.history_rows(asked.numbering, asked.range.from.row, 0)?;
    if kept.numbering != asked.numbering || kept.first > asked.range.from.row {
        return Ok(None);
    }
    mirror.text(asked.numbering, asked.range, asked.rectangle).map(Some)
}

fn failed(what: &str, e: &MirrorError) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("{what}: {e}"))
}
