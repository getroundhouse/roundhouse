use std::time::Instant;

use protocol::client::ApiError;
use protocol::client::projects::Rename;
use protocol::model::Project;
use rusqlite::params;

use super::super::{Store, StoreError};
use super::add::project;

pub(crate) enum Renaming {
    TimedOut,
    Applied(Box<Project>),
    ProjectMissing,
    EmptyName,
    ControlCharacter,
}

pub(crate) fn checked_name(name: &str) -> Result<&str, Renaming> {
    if name.trim().is_empty() {
        Err(Renaming::EmptyName)
    } else if name.chars().any(char::is_control) {
        Err(Renaming::ControlCharacter)
    } else {
        Ok(name.trim())
    }
}

impl Store {
    pub(crate) fn rename_project(
        &self,
        request: &Rename,
        deadline: Option<Instant>,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Renaming, ApiError> {
        let Some(mut writer) = self.writer_until(deadline) else { return Ok(Renaming::TimedOut) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let name = match checked_name(&request.name) {
            Ok(name) => name,
            Err(reason) => return Ok(reason),
        };
        let id = &request.project;
        let exists = tx
            .prepare_cached("SELECT 1 FROM projects WHERE id = ?")
            .and_then(|mut stmt| stmt.exists([id.as_str()]))
            .map_err(StoreError::from)?;
        if !exists {
            return Ok(Renaming::ProjectMissing);
        }
        tx.execute("UPDATE projects SET name = ?2 WHERE id = ?1 AND name != ?2", params![id.as_str(), name])
            .map_err(StoreError::from)?;
        let result = project(&tx, id)?;
        tx.commit().map_err(StoreError::from)?;
        self.project_changes.send_replace(());
        Ok(Renaming::Applied(Box::new(result)))
    }
}
