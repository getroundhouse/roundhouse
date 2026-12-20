//! A start's files: their records wait in its `start`, beside the prompt, and their bytes in the start's folder, until
//! the commit that queues the prompt makes them its chat's. Whatever ends the start first, or takes its prompt out of
//! the queue, lets go of them, whether or not the asking chat still follows it.

use std::collections::HashSet;

use protocol::model::{AttachmentId, QueueOrigin, QueuedPrompt, SessionId, WorkspaceId};
use rusqlite::Connection;

use super::super::drafts::let_go;
use super::super::{OneValue, Store, StoreError, lock};
use super::pending::PendingStart;

/// The bytes of a start's files that a commit left nothing to send, which the hub removes once it's committed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FilesLetGo {
    /// Each workspace whose start went before its prompt was queued, with the folder its files waited in.
    pub starts: Vec<WorkspaceId>,
    /// Each chat's files of a start's prompt: copied into its folder for a prompt that was never queued, or let go of
    /// with the prompt as it was taken out of the queue.
    pub chats: Vec<(SessionId, Vec<AttachmentId>)>,
}

impl FilesLetGo {
    /// What the start of `workspace` kept, which was cleared before its prompt was queued.
    pub(super) fn of_cleared(workspace: &WorkspaceId, start: &PendingStart) -> Self {
        if start.files.is_empty() {
            return Self::default();
        }
        let ids = start.files.iter().map(|file| file.id.clone()).collect();
        let chats = start.session.clone().map(|chat| (chat, ids)).into_iter().collect();
        Self { starts: vec![workspace.clone()], chats }
    }

    pub fn extend(&mut self, other: FilesLetGo) {
        let FilesLetGo { starts, chats } = other;
        self.starts.extend(starts);
        self.chats.extend(chats);
    }
}

/// Lets go of the files of `prompt`, taken out of `session`'s queue, on `conn`, once the queue is written without it.
/// Starts and messages from other chats bring their own copies of the files.
pub(in super::super) fn let_go_of_taken_out_on(
    conn: &Connection,
    session: &SessionId,
    prompt: &QueuedPrompt,
) -> Result<FilesLetGo, StoreError> {
    if prompt.intent().origin != QueueOrigin::Chat {
        return Ok(FilesLetGo::default());
    }
    let mut let_go_of = Vec::new();
    for file in &prompt.prompt.files {
        if let_go(conn, session, &file.id)? {
            let_go_of.push(file.id.clone());
        }
    }
    let chats = if let_go_of.is_empty() { Vec::new() } else { vec![(session.clone(), let_go_of)] };
    Ok(FilesLetGo { starts: Vec::new(), chats })
}

impl Store {
    /// Each workspace with a start, whose folder of files the hub keeps as it starts.
    pub fn workspaces_starting(&self) -> Result<HashSet<WorkspaceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare("SELECT id FROM workspaces WHERE start IS NOT NULL")?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(WorkspaceId::from)).collect::<Result<_, _>>()?)
    }
}
