use std::time::Instant;

use protocol::client::ApiError;
use protocol::client::sidebar::{Edit, EditOutcome, SectionId};
use protocol::model::Title;
use rusqlite::{Transaction, params};

use crate::store::{OneValue, Saved, Store, StoreError, database, lock, text_of};

impl Store {
    pub(crate) fn edit_sidebar_until(
        &self,
        edit: &Edit,
        deadline: Instant,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Option<EditOutcome>, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        Ok(Some(self.edit_on_writer(tx, edit)?))
    }

    pub(crate) fn edit_sidebar(&self, edit: &Edit) -> Result<EditOutcome, StoreError> {
        self.edit_on_writer(lock(&self.writer).transaction()?, edit)
    }

    fn edit_on_writer(&self, tx: Transaction<'_>, edit: &Edit) -> Result<EditOutcome, StoreError> {
        let before = tx.total_changes();
        let outcome = apply(&tx, edit)?;
        if matches!(outcome, EditOutcome::Applied | EditOutcome::Created { .. }) {
            let changed = tx.total_changes() != before;
            if changed {
                database::bump(&tx, "rev")?;
            }
            self.commit_rpc(tx, || Saved::Sidebar(outcome.clone()))?;
            if changed {
                self.sidebar_changes.send_replace(());
            }
        }
        Ok(outcome)
    }
}

fn apply(tx: &Transaction<'_>, edit: &Edit) -> rusqlite::Result<EditOutcome> {
    if let Edit::Move { workspace, .. } | Edit::Pin { workspace, .. } = edit
        && !tx.prepare_cached("SELECT 1 FROM workspaces WHERE id = ?")?.exists([workspace.as_str()])?
    {
        return Ok(EditOutcome::MissingWorkspace);
    }
    match edit {
        Edit::Create { name, icon } => {
            let Ok(name) = Title::typed(name) else { return Ok(EditOutcome::InvalidName) };
            let id = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO sidebar_sections(id, name, icon, position)
                 SELECT ?1, ?2, ?3, COALESCE(MAX(position), 0) + 1 FROM sidebar_sections",
                params![id, name.as_str(), icon.as_ref().map(text_of)],
            )?;
            return Ok(EditOutcome::Created { id: id.into() });
        }
        Edit::Rename { id, name, icon } => {
            let Ok(name) = Title::typed(name) else { return Ok(EditOutcome::InvalidName) };
            if !exists(tx, id)? {
                return Ok(EditOutcome::MissingSection);
            }
            tx.execute(
                "UPDATE sidebar_sections SET name = ?2, icon = ?3 WHERE id = ?1 AND (name != ?2 OR icon IS NOT ?3)",
                params![id.as_str(), name.as_str(), icon.as_ref().map(text_of)],
            )?;
        }
        Edit::Remove { id } => {
            if tx.execute("DELETE FROM sidebar_sections WHERE id = ?", [id.as_str()])? == 0 {
                return Ok(EditOutcome::MissingSection);
            }
        }
        Edit::Move { workspace, section: Some(id) } => {
            if !exists(tx, id)? {
                return Ok(EditOutcome::MissingSection);
            }
            tx.execute(
                "INSERT INTO sidebar_members(workspace_id, section_id) VALUES (?1, ?2)
                 ON CONFLICT(workspace_id) DO UPDATE SET section_id = ?2 WHERE section_id != ?2",
                [workspace.as_str(), id.as_str()],
            )?;
        }
        Edit::Move { workspace, section: None } => {
            tx.execute("DELETE FROM sidebar_members WHERE workspace_id = ?", [workspace.as_str()])?;
        }
        Edit::Pin { workspace, pinned } => {
            let sql = if *pinned {
                "INSERT OR IGNORE INTO sidebar_pins(workspace_id) VALUES (?)"
            } else {
                "DELETE FROM sidebar_pins WHERE workspace_id = ?"
            };
            tx.execute(sql, [workspace.as_str()])?;
        }
        Edit::Reorder { id, before } => return reorder(tx, id, before.as_ref()),
    }
    Ok(EditOutcome::Applied)
}

fn exists(tx: &Transaction<'_>, id: &SectionId) -> rusqlite::Result<bool> {
    tx.prepare_cached("SELECT 1 FROM sidebar_sections WHERE id = ?")?.exists([id.as_str()])
}

fn reorder(tx: &Transaction<'_>, id: &SectionId, before: Option<&SectionId>) -> rusqlite::Result<EditOutcome> {
    let mut ids = tx
        .prepare_cached("SELECT id FROM sidebar_sections ORDER BY position")?
        .query_map([], OneValue::read::<String>)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(from) = ids.iter().position(|key| key == id.as_str()) else { return Ok(EditOutcome::MissingSection) };
    if before == Some(id) {
        return Ok(EditOutcome::Applied);
    }
    let moved = ids.remove(from);
    let to = if let Some(target) = before {
        let Some(index) = ids.iter().position(|key| key == target.as_str()) else {
            return Ok(EditOutcome::MissingSection);
        };
        index
    } else {
        ids.len()
    };
    if from != to {
        ids.insert(to, moved);
        let mut write =
            tx.prepare_cached("UPDATE sidebar_sections SET position = ?1 WHERE id = ?2 AND position != ?1")?;
        for (position, key) in (1_i64..).zip(ids) {
            write.execute(params![position, key])?;
        }
    }
    Ok(EditOutcome::Applied)
}
