use std::collections::HashMap;

use hub::WorkerSender;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::{
    PictureSending, TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalSize, TerminalTextReply,
};
use protocol::worker::{
    RunningTerminal, TerminalBounds, TerminalFit, TerminalRows, TerminalStart, TerminalText, TerminalWatch, WorkerFrame,
};
use terminal_state::{Mirror, MirrorError};

/// The initial size and byte stream drawn into a stand-in terminal's Ghostty [`Mirror`].
#[derive(Clone, Debug)]
pub struct TerminalShows {
    pub size: TerminalSize,
    pub bytes: Vec<u8>,
}

struct LiveTerminal {
    size: TerminalSize,
    bytes: Vec<u8>,
    opened_at_ms: i64,
    watching: bool,
    sending: PictureSending,
}

impl LiveTerminal {
    fn mirror(&self) -> Result<Mirror, ApiError> {
        let mut mirror = Mirror::new(self.size).map_err(|e| failed(&e))?;
        mirror.write(&self.bytes);
        Ok(mirror)
    }
}

#[derive(Default)]
pub(crate) struct TerminalsState {
    terminals: HashMap<TerminalId, LiveTerminal>,
}

impl TerminalsState {
    pub(crate) fn seed(&mut self, id: TerminalId, opened_at_ms: i64, shows: &TerminalShows) {
        self.terminals.insert(
            id,
            LiveTerminal {
                size: shows.size,
                bytes: shows.bytes.clone(),
                opened_at_ms,
                watching: false,
                sending: PictureSending::default(),
            },
        );
    }

    pub(crate) fn start(&mut self, start: &TerminalStart) {
        if self.terminals.contains_key(&start.terminal) {
            return;
        }
        self.terminals.insert(
            start.terminal.clone(),
            LiveTerminal {
                size: start.size,
                bytes: Vec::new(),
                opened_at_ms: start.opened_at_ms,
                watching: false,
                sending: PictureSending::default(),
            },
        );
    }

    pub(crate) fn stop(&mut self, id: &TerminalId) {
        self.terminals.remove(id);
    }

    pub(crate) fn running(&self) -> Vec<RunningTerminal> {
        self.terminals
            .iter()
            .map(|(id, term)| RunningTerminal { terminal: id.clone(), opened_at_ms: term.opened_at_ms })
            .collect()
    }

    pub(crate) fn watch(&mut self, watch: &TerminalWatch, sender: &WorkerSender) -> Result<(), ApiError> {
        let term = self.term_mut(&watch.terminal)?;
        term.watching = watch.watching;
        if watch.watching {
            term.sending = PictureSending::default();
            send_picture(&watch.terminal, term, sender)?;
        }
        Ok(())
    }

    pub(crate) fn write_output(
        &mut self,
        id: &TerminalId,
        bytes: &[u8],
        sender: &WorkerSender,
    ) -> Result<(), ApiError> {
        let term = self.term_mut(id)?;
        term.bytes.extend_from_slice(bytes);
        if term.watching {
            send_picture(id, term, sender)?;
        }
        Ok(())
    }

    pub(crate) fn fit(&mut self, fit: &TerminalFit, sender: &WorkerSender) -> Result<TerminalFitReply, ApiError> {
        let term = self.term_mut(&fit.terminal)?;
        let mut mirror = term.mirror()?;
        let tracked = mirror.track(fit.numbering, &fit.keep).map_err(|e| failed(&e))?;
        mirror.resize(fit.size).map_err(|e| failed(&e))?;
        let reply = mirror.tracked(&tracked).map_err(|e| failed(&e))?;
        term.size = fit.size;
        if term.watching {
            term.sending = PictureSending::default();
            send_picture(&fit.terminal, term, sender)?;
        }
        Ok(reply)
    }

    pub(crate) fn rows(&mut self, rows: &TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        let term = self.term_mut(&rows.terminal)?;
        term.mirror()?.history_rows(rows.numbering, rows.from, rows.count).map_err(|e| failed(&e))
    }

    pub(crate) fn bounds(&mut self, bounds: &TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        let term = self.term_mut(&bounds.terminal)?;
        term.mirror()?.bounds(bounds.numbering, bounds.at, bounds.of).map_err(|e| failed(&e))
    }

    pub(crate) fn text(&mut self, text: &TerminalText) -> Result<TerminalTextReply, ApiError> {
        let term = self.term_mut(&text.terminal)?;
        term.mirror()?.text(text.numbering, text.range, text.rectangle).map_err(|e| failed(&e))
    }

    fn term_mut(&mut self, id: &TerminalId) -> Result<&mut LiveTerminal, ApiError> {
        self.terminals
            .get_mut(id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("stand-in worker has no terminal {id}")))
    }
}

fn send_picture(id: &TerminalId, term: &mut LiveTerminal, sender: &WorkerSender) -> Result<(), ApiError> {
    let mut mirror = term.mirror()?;
    let shown = mirror.shown().map_err(|e| failed(&e))?;
    let mut next = term.sending.next(shown, |number| mirror.history_row(number));
    while let Some(picture) = next {
        let _ = sender.send(WorkerFrame::TerminalPicture { terminal: id.clone(), picture });
        next = term.sending.rest();
    }
    Ok(())
}

fn failed(e: &MirrorError) -> ApiError {
    ApiError::new(ErrorCode::Internal, format!("stand-in terminal error: {e}"))
}
