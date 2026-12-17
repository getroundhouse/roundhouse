use std::sync::{Arc, Weak};
use std::time::Instant;

use protocol::client::Request;
use protocol::client::terminals::{
    TerminalBounds, TerminalClose, TerminalFit, TerminalOpen, TerminalRows, TerminalText, TerminalTyped,
};
use protocol::model::{Rev, Terminal, TerminalId, WorkspaceId};
use protocol::terminal::reads::{ReadResult, TerminalsClient};
use protocol::terminal::{
    Numbering, RowNumber, TerminalFitReply, TerminalPoint, TerminalSize, TerminalTextReply, Typed,
};

use super::connection::Inner;
use super::sent_call::SentCall;
use super::{ClientError, Connection, Result};

// Goes at client protocol 7. On 6 the view submits rows and bounds on control and reads text on a stream.
pub(super) enum TerminalRead<R: Request> {
    Control(SentCall<R>),
    Application(rrpc::Pending<ReadResult<R::Reply>>),
}

impl<R: Request> TerminalRead<R> {
    pub(super) fn reply(self) -> Option<R::Reply> {
        match self {
            Self::Control(sent) => sent.reply().ok(),
            Self::Application(sent) => sent.wait().ok()?.ok(),
        }
    }
}

/// Identifies a reply without keeping its connection open while it waits for the view.
pub(super) struct ReadOrigin(Weak<Inner>);

impl ReadOrigin {
    pub(super) fn matches(&self, current: &Connection) -> bool {
        !current.is_disconnected() && self.0.ptr_eq(&Arc::downgrade(&current.inner))
    }
}

impl Connection {
    pub(super) fn read_origin(&self) -> ReadOrigin {
        ReadOrigin(Arc::downgrade(&self.inner))
    }

    fn terminals(&self) -> Result<Option<TerminalsClient>> {
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        Ok(self.application_client().cloned().map(TerminalsClient::new))
    }

    pub(super) fn send_rows(&self, request: TerminalRows) -> Result<TerminalRead<TerminalRows>> {
        Ok(match self.terminals()? {
            Some(client) => TerminalRead::Application(client.rows(request).enqueue()?),
            None => TerminalRead::Control(self.send_call(request)?),
        })
    }

    pub(super) fn send_bounds(&self, request: TerminalBounds) -> Result<TerminalRead<TerminalBounds>> {
        Ok(match self.terminals()? {
            Some(client) => TerminalRead::Application(client.bounds(request).enqueue()?),
            None => TerminalRead::Control(self.send_call(request)?),
        })
    }
}

impl Connection {
    /// `id` is new to the workspace, so opening it again opens it once.
    pub fn terminal_open(&self, workspace_id: &WorkspaceId, id: &TerminalId, size: TerminalSize) -> Result<Terminal> {
        self.call(TerminalOpen { workspace_id: workspace_id.clone(), id: id.clone(), size })
    }

    /// Sent without waiting for the reply, so a burst of keys isn't held to one a round trip. It still arrives in
    /// order, since a connection writes one request at a time. What's pressed with no connection fails, and is dropped.
    pub fn terminal_typed(&self, id: &TerminalId, typed: Typed) -> Result<()> {
        self.inner.send_only(TerminalTyped { id: id.clone(), typed }.into_request())
    }

    /// Fits the terminal to `size`, in order with what's pressed. `keep` is in `numbering`, and the reply says where
    /// each went in the numbering the new size starts.
    pub fn terminal_fit(
        &self,
        id: &TerminalId,
        size: TerminalSize,
        numbering: Numbering,
        keep: Vec<TerminalPoint>,
    ) -> Result<TerminalFitReply> {
        self.call(TerminalFit { id: id.clone(), size, numbering, keep })
    }

    pub(super) fn terminal_text(
        &self,
        request: TerminalText,
        first: RowNumber,
        continuing: Option<Rev>,
        deadline: Instant,
    ) -> Option<(Option<Rev>, TerminalTextReply)> {
        let Some(client) = self.terminals().ok()? else { return Some((None, self.call(request).ok()?)) };
        let sent = client.text(request, continuing).until(deadline).enqueue().ok()?;
        let answer = sent.wait().ok()?.ok()?;
        (answer.first <= first).then_some((Some(answer.record), answer.page))
    }

    /// Returns the terminal's record as it last was, without waiting for the shell to end.
    pub fn terminal_close(&self, id: &TerminalId) -> Result<Terminal> {
        self.call(TerminalClose { id: id.clone() })
    }
}
