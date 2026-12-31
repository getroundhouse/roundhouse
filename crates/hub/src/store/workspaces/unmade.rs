//! A workspace that goes before it's made: one whose making failed, and each the last hub left being made. Each ends
//! the follow of its start, if an agent started it, in the commit that deletes it, since the follow outlives it.

use protocol::model::{Rev, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::params;

use super::super::follows::Judged;
use super::super::instances::InstanceStage;
use super::super::starts::{cut_off_on, not_made_on};
use super::super::{Columns, Store, StoreError, WorkspaceFact, current_rev, lock, text_of};
use super::workspace_rows::{WorkspaceColumns, workspace_from_row, workspace_on};

impl Store {
    /// Deletes the workspace whose making failed for `why`, with what that told. No revision if there was nothing to
    /// delete.
    pub fn discard_workspace(&self, id: &WorkspaceId, why: &str) -> Result<(Option<Rev>, Judged), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let workspace = match workspace_on(&tx, id) {
            Ok(workspace) => workspace,
            Err(StoreError::NotFound { .. }) => return Ok((None, Judged::default())),
            Err(e) => return Err(e),
        };
        let told = not_made_on(&tx, &workspace, why, self.clock.now_ms())?;
        tx.execute("DELETE FROM workspaces WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        tx.commit()?;
        self.starts_changed(&workspace.started_by);
        self.workspace_changed(id, &[WorkspaceFact::Deleted]);
        self.sidebar_changes.send_replace(());
        Ok((Some(rev), told))
    }

    /// Its instance is marked to be destroyed, however far it got, since nothing else names it once the workspace goes.
    /// The agent that started one hears it was cut off as the next hub sends what it queued.
    pub fn take_unfinished_workspaces(&self) -> Result<Vec<Workspace>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let creating = text_of(&WorkspaceStatus::Creating);
        let workspaces = {
            let mut statement =
                tx.prepare_cached(&format!("SELECT {} FROM workspaces WHERE status = ?", WorkspaceColumns::LIST))?;
            let rows = statement.query_map([&creating], workspace_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for workspace in &workspaces {
            cut_off_on(&tx, workspace, self.clock.now_ms())?;
        }
        tx.execute(
            "UPDATE instances SET stage = ?1 WHERE id IN (SELECT instance_id FROM workspaces WHERE status = ?2)",
            params![text_of(&InstanceStage::Destroying), creating],
        )?;
        tx.execute("DELETE FROM workspaces WHERE status = ?", [&creating])?;
        tx.commit()?;
        for workspace in &workspaces {
            self.starts_changed(&workspace.started_by);
        }
        if !workspaces.is_empty() {
            self.sidebar_changes.send_replace(());
        }
        Ok(workspaces)
    }
}
