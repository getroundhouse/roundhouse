use protocol::model::{BranchName, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::params;

use super::super::{Saved, Store, StoreError, lock, text_of};
use super::workspace_on;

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
        self.commit_rpc(tx, || Saved::Workspace(id.clone()))?;
        Ok(workspace)
    }
}
