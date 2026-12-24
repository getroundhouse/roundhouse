use protocol::client::sidebar::{Section, Sections};
use protocol::model::WorkspaceId;
use rusqlite::Statement;
use tokio::sync::watch;

use crate::store::{ByColumn, Columns, OneValue, Scan, Store, StoreError, columns, current_rev, lock, maybe_text_at};

columns! {
    struct Heading { id, name, icon }
}

impl Store {
    pub(crate) fn sidebar_changes(&self) -> watch::Receiver<()> {
        self.sidebar_changes.subscribe()
    }

    pub(crate) fn sidebar(&self, scan: Option<&Scan>) -> Result<Sections, StoreError> {
        let mut reader = match scan {
            Some(scan) => self.reader_for(scan).ok_or(StoreError::ListExpired)?,
            None => lock(&self.reader),
        };
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let mut sections = Vec::new();
        let c = Heading::at(0);
        let mut headings =
            tx.prepare_cached(&format!("SELECT {} FROM sidebar_sections ORDER BY position", Heading::LIST))?;
        let mut members =
            tx.prepare_cached("SELECT workspace_id FROM sidebar_members WHERE section_id = ? ORDER BY workspace_id")?;
        let mut rows = headings.query([])?;
        while let Some(row) = rows.next()? {
            if scan.is_some_and(|s| !s.active()) {
                return Err(StoreError::ListExpired);
            }
            let id = row.at::<String>(c.id)?;
            sections.push(Section {
                workspaces: workspaces(&mut members, [&id], scan)?,
                id: id.into(),
                name: row.at(c.name)?,
                icon: maybe_text_at(row, c.icon)?,
            });
        }
        let mut pins = tx.prepare_cached("SELECT workspace_id FROM sidebar_pins ORDER BY workspace_id")?;
        let pinned = workspaces(&mut pins, [], scan)?;
        Ok(Sections { through, sections, pinned })
    }
}

fn workspaces(
    stmt: &mut Statement<'_>,
    args: impl rusqlite::Params,
    scan: Option<&Scan>,
) -> Result<Vec<WorkspaceId>, StoreError> {
    stmt.query_map(args, OneValue::read::<String>)?
        .map(|row| {
            if scan.is_some_and(|s| !s.active()) {
                return Err(StoreError::ListExpired);
            }
            Ok(row?.into())
        })
        .collect()
}
