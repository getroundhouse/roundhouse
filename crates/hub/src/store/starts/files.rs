//! A start's files: their records wait in its `start`, beside the prompt, and their bytes in the start's folder, until
//! the commit that sends the prompt makes them its chat's. Whatever ends the start first lets go of them, whether or
//! not the asking chat still follows it.

use std::collections::HashSet;

use protocol::model::{AttachmentId, SessionId, WorkspaceId};

use super::super::{OneValue, Store, StoreError, lock};
use super::pending::PendingStart;

/// The bytes of a start's files that a commit left nothing to send, which the hub removes once it's committed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FilesLetGo {
    /// Each workspace whose start went before its prompt was sent, with the folder its files waited in.
    pub starts: Vec<WorkspaceId>,
    /// Each chat's files that no prompt carries any more: copied into its folder for a start that never sent its
    /// prompt, or brought by another chat's prompt that was taken out of the queue.
    pub chats: Vec<(SessionId, Vec<AttachmentId>)>,
}

impl FilesLetGo {
    /// What the start of `workspace` kept, which was cleared before its prompt was sent.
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

impl Store {
    /// Each workspace with a start, whose folder of files the hub keeps as it starts.
    pub fn workspaces_starting(&self) -> Result<HashSet<WorkspaceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare("SELECT id FROM workspaces WHERE start IS NOT NULL")?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(WorkspaceId::from)).collect::<Result<_, _>>()?)
    }
}
