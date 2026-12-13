use std::sync::atomic::{AtomicI64, AtomicU16, AtomicUsize, Ordering};

use protocol::model::{PORTS_PER_WORKSPACE, ProjectId, SessionId, TerminalId, WorkspaceId};

use crate::builder::{RECORD_GAP_MS, START_MS};

/// The first of the ports the harness gives its first workspace.
const FIRST_PORT: u16 = 4000;

/// The IDs, times and ports the harness chooses for what it makes, in place of those the hub would, so a picture of
/// what it made is the same each time. Each counts on from those it chose before, so none is chosen twice, even of a
/// record removed since.
#[derive(Default)]
pub(crate) struct Chosen {
    times: AtomicI64,
    projects: AtomicUsize,
    workspaces: AtomicU16,
    chats: AtomicUsize,
    terminals: AtomicUsize,
}

impl Chosen {
    /// A minute after the last.
    pub(crate) fn time(&self) -> i64 {
        START_MS + RECORD_GAP_MS * (self.times.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub(crate) fn project(&self) -> ProjectId {
        ProjectId::from(format!("repo-{}", self.projects.fetch_add(1, Ordering::Relaxed) + 1))
    }

    /// The workspace's ID, and the first of its ports.
    pub(crate) fn workspace(&self) -> (WorkspaceId, u16) {
        let before = self.workspaces.fetch_add(1, Ordering::Relaxed);
        (WorkspaceId::from(format!("ws-{}", before + 1)), FIRST_PORT + PORTS_PER_WORKSPACE * before)
    }

    pub(crate) fn chat(&self) -> SessionId {
        SessionId::from(format!("chat-{}", self.chats.fetch_add(1, Ordering::Relaxed) + 1))
    }

    /// The chat [`Chosen::chat`] chose last.
    pub(crate) fn last_chat(&self) -> Option<SessionId> {
        let chats = self.chats.load(Ordering::Relaxed);
        (chats > 0).then(|| SessionId::from(format!("chat-{chats}")))
    }

    pub(crate) fn terminal(&self) -> TerminalId {
        TerminalId::from(format!("term-{}", self.terminals.fetch_add(1, Ordering::Relaxed) + 1))
    }
}
