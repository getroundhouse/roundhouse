use protocol::model::{BranchName, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::{Connection, params};

use super::super::{Saved, Store, StoreError, WorkspaceFact, lock, text_of};
use super::{Move, workspace_on};

/// Check and claim the move in the same transaction as whatever asked for it.
pub(in crate::store) fn start_move_on(
    tx: &Connection,
    id: &WorkspaceId,
    moving: Move,
) -> Result<Option<Workspace>, StoreError> {
    if matches!(moving, Move::Restore) {
        let workspace = workspace_on(tx, id)?;
        super::super::repos::check_membership(tx, &workspace.project_id, workspace.repository_id.as_ref())?;
    }
    let changed = tx.execute(
        "UPDATE workspaces SET status = ? WHERE id = ? AND status = ?",
        params![text_of(&moving.during()), id.as_str(), text_of(&moving.before())],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    tx.execute("DELETE FROM archives_after_turn WHERE workspace_id = ?", [id.as_str()])?;
    workspace_on(tx, id).map(Some)
}

impl Store {
    /// The initial row only reserves the name. Record a successful creation once the provider and
    /// worker have made the workspace. A restart discards any reservation still waiting on them.
    pub fn workspace_ready(
        &self,
        id: &WorkspaceId,
        path: &str,
        branch: &BranchName,
        base_ref: &str,
    ) -> Result<Workspace, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        tx.execute(
            "UPDATE workspaces SET path = ?, branch = ?, base_ref = ?, status = ? WHERE id = ?",
            params![path, branch.as_str(), base_ref, text_of(&WorkspaceStatus::Ready), id.as_str()],
        )?;
        let workspace = workspace_on(&tx, id)?;
        if workspace.provider.is_local() {
            super::super::local_storage::clone_ready(&tx, &workspace.instance_id)?;
        }
        self.commit_rpc(tx, || Saved::Workspace(id.clone()))?;
        self.workspace_changed(id, &[WorkspaceFact::Row]);
        Ok(workspace)
    }
}
