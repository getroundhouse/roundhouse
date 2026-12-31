use protocol::model::{ClientRequestId, SectionId, Workspace};
use rusqlite::params;

use super::{WorkspacePlacement, insert_workspace_on};
use crate::store::made::{Made, inserted, made_by};
use crate::store::{Store, StoreError, WorkspaceFact, lock};

impl Store {
    /// `None` if its name is taken in its repository. Its instance is recorded with it, so it's recorded before its
    /// provider is asked for it.
    pub fn insert_workspace(
        &self,
        workspace: &Workspace,
        placement: &WorkspacePlacement,
        client_request_id: Option<&ClientRequestId>,
    ) -> Result<Option<Made<Workspace>>, StoreError> {
        self.insert_workspace_in(workspace, placement, client_request_id, None)
    }

    pub(crate) fn insert_workspace_in(
        &self,
        workspace: &Workspace,
        placement: &WorkspacePlacement,
        client_request_id: Option<&ClientRequestId>,
        section: Option<&SectionId>,
    ) -> Result<Option<Made<Workspace>>, StoreError> {
        let mut conn = lock(&self.writer);
        if let Some(made) = made_by(&conn, client_request_id)? {
            return Ok(Some(Made::Earlier(made)));
        }
        let tx = conn.transaction()?;
        if !insert_workspace_on(&tx, workspace, placement, client_request_id)? {
            return Ok(None);
        }
        // The section may have gone while the dialog was open. In that case the workspace starts in Unsorted.
        let placed = if let Some(id) = section {
            tx.execute(
                "INSERT INTO sidebar_members(workspace_id, section_id) SELECT ?1, id FROM sidebar_sections WHERE id = ?2",
                params![workspace.id.as_str(), id.as_str()],
            )? > 0
        } else {
            false
        };
        let made = inserted(&tx, workspace.id.as_str())?;
        tx.commit()?;
        self.starts_changed(&workspace.started_by);
        self.workspace_changed(&workspace.id, &[WorkspaceFact::Row]);
        if placed {
            self.sidebar_changes.send_replace(());
        }
        Ok(Some(made))
    }
}
