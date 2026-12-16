use std::time::Instant;

use protocol::client::projects::Rename;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Project, Rev};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

use super::super::operations::{Operation, Previous};
use super::super::{Saved, Store, StoreError, lock};
use super::add::project;

/// Keep the accepted spelling and the receipt together. A later settings change can advance the
/// project's revision even if the name hasn't changed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedRename {
    Renamed { name: String, revision: Rev },
    ProjectMissing,
    EmptyName,
    ControlCharacter,
}

pub(crate) struct RenameKey {
    pub operation: Operation,
    pub historical: Vec<Operation>,
}

pub(crate) enum Renaming {
    TimedOut,
    Applied(Box<Project>),
    Recorded(SavedRename),
    Historical,
}

pub(crate) fn checked_name(name: &str) -> Result<&str, SavedRename> {
    if name.trim().is_empty() {
        Err(SavedRename::EmptyName)
    } else if name.chars().any(char::is_control) {
        Err(SavedRename::ControlCharacter)
    } else {
        Ok(name.trim())
    }
}

impl Store {
    /// Serialize replay with the edit, including two calls that arrived on different connections.
    pub(crate) fn rename_project(
        &self,
        request: &Rename,
        key: Option<&RenameKey>,
        deadline: Option<Instant>,
        authorize: impl Fn() -> Result<(), ApiError>,
    ) -> Result<Renaming, ApiError> {
        // A free mutex can still be acquired after the blocking pool used up the budget.
        // Once admitted, finish the whole transaction even if the reply times out.
        let mut writer = match deadline {
            None => lock(&self.writer),
            Some(until) => match self.writer.try_lock_until(until) {
                Some(writer) if Instant::now() < until => writer,
                _ => return Ok(Renaming::TimedOut),
            },
        };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let exists = tx
            .prepare_cached("SELECT 1 FROM projects WHERE id = ?")
            .and_then(|mut stmt| stmt.exists([request.project.as_str()]))
            .map_err(StoreError::from)?;
        if let Some(key) = key {
            for op in std::iter::once(&key.operation).chain(&key.historical) {
                match self.previous_on(&tx, *op)? {
                    Previous::New => {}
                    Previous::Conflict => {
                        return Err(ApiError::new(ErrorCode::Conflict, "That rename ID is already in use."));
                    }
                    Previous::Same(Saved::Rename(saved)) => {
                        if !exists && matches!(saved, SavedRename::Renamed { .. }) {
                            return Err(ApiError::new(ErrorCode::Unauthorized, "The project is no longer accessible."));
                        }
                        return Ok(Renaming::Recorded(saved));
                    }
                    Previous::Same(Saved::Project(id)) if id == request.project => return Ok(Renaming::Historical),
                    Previous::Same(_) => {
                        return Err(crate::error::internal("the receipt belongs to another operation"));
                    }
                }
            }
        }
        // The operation can expire in the writer queue. Never treat a newly expired receipt as
        // permission to perform its mutation again.
        if key.and_then(|key| key.operation.issued_ms()).is_some_and(|issued| issued <= self.cutoff()) {
            return Err(ApiError::new(ErrorCode::Unavailable, "The retry window expired."));
        }
        let name = checked_name(&request.name)
            .and_then(|name| if exists { Ok(name) } else { Err(SavedRename::ProjectMissing) });
        let operation = key.map(|key| key.operation);
        match name {
            Ok(name) => Ok(Renaming::Applied(Box::new(self.write_rename(tx, &request.project, name, operation)?))),
            Err(reason) => {
                if operation.is_some_and(|op| op.issued_ms().is_some()) {
                    self.commit_operation(tx, operation, || Saved::Rename(reason.clone()))?;
                }
                Ok(Renaming::Recorded(reason))
            }
        }
    }

    pub(in crate::store) fn write_rename(
        &self,
        tx: Transaction<'_>,
        id: &protocol::model::ProjectId,
        name: &str,
        operation: Option<Operation>,
    ) -> Result<Project, StoreError> {
        tx.execute("UPDATE projects SET name = ?2 WHERE id = ?1 AND name != ?2", params![id.as_str(), name])?;
        let result = project(&tx, id)?;
        self.commit_operation(tx, operation, || {
            if operation.is_some_and(|op| op.issued_ms().is_some()) {
                Saved::Rename(SavedRename::Renamed { name: result.name.clone(), revision: result.rev })
            } else {
                Saved::Project(result.id.clone())
            }
        })?;
        // A same-name save can acknowledge a settings revision. A quiet reader needs progress too.
        self.project_changes.send_replace(());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::projects::Edit;
    use protocol::model::ProjectId;

    use super::*;
    use crate::clock::Clock;
    use crate::hub::projects::changes;
    use crate::store::tests::open_in;

    #[test]
    fn a_removed_project_is_absent_from_the_list_and_its_old_name_is_no_longer_available() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open_in(dir.path());
        store.clock = Clock::fixed(100);
        let id = ProjectId::from("a");
        store.add_project(&id, &"repo".into(), "Original", "/repo", 0).unwrap();
        let key = RenameKey { operation: Operation::new([1; 32], [2; 32]).issued(100), historical: vec![] };
        let request = Rename { project: id.clone(), name: "Alpha".into() };
        let _ = store.rename_project(&request, Some(&key), None, || Ok(())).unwrap();
        let before = store.project_summaries().unwrap();
        // The product has no project removal command. Exercise the authoritative reread after deletion.
        store.delete("projects", id.as_str()).unwrap();
        let after = store.project_summaries().unwrap();
        let edit = changes(&before, &after).unwrap();
        assert_eq!(edit.first, Edit::Removed(id));
        assert!(edit.rest.is_empty());
        assert!(after.through > before.through);
        let refused = store.rename_project(&request, Some(&key), None, || Ok(())).err().unwrap();
        assert_eq!(refused.code, ErrorCode::Unauthorized);
    }

    #[test]
    fn a_request_that_expired_while_waiting_for_the_writer_cannot_rename_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open_in(dir.path());
        store.clock = Clock::fixed(100);
        let id = ProjectId::from("a");
        store.add_project(&id, &"repo".into(), "Original", "/repo", 0).unwrap();
        let key = RenameKey { operation: Operation::new([1; 32], [2; 32]).issued(100), historical: vec![] };
        let request = Rename { project: id, name: "Alpha".into() };
        let _ = store.rename_project(&request, Some(&key), None, || Ok(())).unwrap();
        let beta = Rename { name: "Beta".into(), ..request.clone() };
        let _ = store.rename_project(&beta, None, None, || Ok(())).unwrap();
        store.clock.advance(7 * 24 * 60 * 60 * 1000);
        let late = store.rename_project(&request, Some(&key), None, || Ok(())).err().unwrap();
        assert_eq!(late.code, ErrorCode::Unavailable);
        assert_eq!(store.get_project(&request.project).unwrap().name, "Beta");
    }
}
