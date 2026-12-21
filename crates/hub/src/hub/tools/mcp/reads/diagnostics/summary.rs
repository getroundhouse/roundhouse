//! A snapshot borrows the authorized records for one read. No section has a handle
//! to the hub, a command runner, or any means to wake a worker or renew a login.

use diagnostics::{Entry, History};
use hub_telemetry::Latest;
use protocol::Build;
use protocol::capability::setup::ToolServerState;
use protocol::event::diagnostic::LoginSource;
use protocol::model::{RunId, Session, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Connection {
    Connected,
    Reconnecting,
    Disconnected,
}

pub(super) struct Worker {
    pub(super) connection: Connection,
    pub(super) protocol: Option<u32>,
    pub(super) build_matches: Option<bool>,
}

pub(super) struct Snapshot<'a> {
    pub(super) build: Build,
    pub(super) workspace: &'a Workspace,
    pub(super) worker: Worker,
    pub(super) chat: Option<Chat<'a>>,
    pub(super) processes: Processes,
    pub(super) read_at_ms: i64,
}

#[derive(Default)]
pub(super) struct Processes {
    pub(super) hub: Option<Latest>,
    pub(super) worker: Option<Latest>,
    pub(super) agent: Option<Latest>,
}

pub(super) struct Chat<'a> {
    pub(super) session: &'a Session,
    pub(super) history: &'a History,
    pub(super) run: Option<RunId>,
    pub(super) selected_login: Option<LoginSource>,
    pub(super) servers: Option<&'a [ToolServerState]>,
}

impl Chat<'_> {
    pub(super) fn started(&self) -> Option<&Entry> {
        self.history.started().filter(|row| self.run.is_some() && row.run == self.run)
    }

    pub(super) fn last_turn(&self) -> Option<&Entry> {
        self.history.last_turn().filter(|e| self.run.is_none() || e.run == self.run)
    }

    pub(super) fn model(&self) -> Option<&str> {
        identifier(self.session.model.as_str())
    }

    pub(super) fn effort(&self) -> Option<&str> {
        self.session.effort.as_str().and_then(identifier)
    }
}

/// Selected IDs come from settings. Adapter-provided words never use this path.
fn identifier(value: &str) -> Option<&str> {
    (value.len() <= 80 && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        .then_some(value)
}
