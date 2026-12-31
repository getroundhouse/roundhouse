//! An agent's start of a workspace is recorded in one commit: the workspace, being made, what it makes and sends, and
//! the asking chat's follow of it, which is the ask's record.

use protocol::model::{AskKey, Follow, Workspace};

use super::super::follows::{Told, follow_by_key, insert_on};
use super::super::workspaces::{WorkspacePlacement, insert_workspace_on, workspace_on};
use super::super::{Fact, Store, StoreError, WorkspaceFact, lock};
use super::pending::{PendingStart, set_pending_on};

/// What recording a start did.
#[derive(Debug, PartialEq)]
pub enum StartRecorded {
    /// The follow an earlier ask with the same key started, whether or not it has ended. Nothing more was recorded.
    Again(Follow),
    /// As they're kept.
    Started { workspace: Box<Workspace>, follow: Follow },
}

impl Store {
    /// Records `workspace`, being made, with `start`, and `follow` of its start, which `key` finds, in one commit. The
    /// asking chat's follow `key` already finds is returned instead, so an ask heard twice starts one workspace.
    /// `None`, recording nothing, if another workspace in its project has its name, so the hub tries the next, as
    /// `Store::insert_workspace` has it do.
    pub fn record_start(
        &self,
        workspace: &Workspace,
        placement: &WorkspacePlacement,
        start: &PendingStart,
        follow: &Follow,
        key: &AskKey,
    ) -> Result<Option<StartRecorded>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(earlier) = follow_by_key(&tx, &follow.chat_id, key)? {
            return Ok(Some(StartRecorded::Again(earlier)));
        }
        if !insert_workspace_on(&tx, workspace, placement, None)? {
            return Ok(None);
        }
        set_pending_on(&tx, &workspace.id, Some(start))?;
        let follow = insert_on(&tx, follow, &Told::default(), Some(key))?;
        let workspace = workspace_on(&tx, &workspace.id)?;
        tx.commit()?;
        self.chat_changed(&follow.chat_id, &follow.workspace_id, &[Fact::Follows]);
        self.starts_changed(&workspace.started_by);
        self.workspace_changed(&workspace.id, &[WorkspaceFact::Row]);
        Ok(Some(StartRecorded::Started { workspace: Box::new(workspace), follow }))
    }
}
