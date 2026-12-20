use std::sync::{Arc, Weak};

use protocol::client::Request;
use protocol::client::terminals::{TerminalClose, TerminalFit, TerminalOpen, TerminalTyped};
use protocol::model::{Terminal, TerminalId, WorkspaceId};
use protocol::terminal::{Numbering, TerminalFitReply, TerminalPoint, TerminalSize, Typed};

use super::connection::Inner;
use super::{Connection, Result};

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

    /// Returns the terminal's record as it last was, without waiting for the shell to end.
    pub fn terminal_close(&self, id: &TerminalId) -> Result<Terminal> {
        self.call(TerminalClose { id: id.clone() })
    }
}
