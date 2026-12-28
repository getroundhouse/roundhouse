use std::path::PathBuf;

use protocol::model::{InstanceId, ProjectId};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::store::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

pub(crate) enum CloneLocation {
    Legacy,
    Folder(PathBuf),
}

columns! {
    struct Start { project_id, url, folder }
}

pub(crate) struct StartingClone {
    pub(crate) project: ProjectId,
    pub(crate) url: String,
    pub(crate) root: PathBuf,
}

fn location(conn: &Connection, project: &ProjectId, url: &str) -> rusqlite::Result<Option<CloneLocation>> {
    conn.query_row(
        "SELECT folder FROM local_clone_storage WHERE project_id=? AND url=?",
        params![project.as_str(), url],
        |row| match OneValue::read::<Option<String>>(row)? {
            Some(folder) => Ok(CloneLocation::Folder(folder.into())),
            None => Ok(CloneLocation::Legacy),
        },
    )
    .optional()
}

impl Store {
    pub(crate) fn clone_location(&self, project: &ProjectId, url: &str) -> Result<Option<CloneLocation>, StoreError> {
        Ok(location(&lock(&self.reader), project, url)?)
    }

    /// A worker that starts during the first fetch must use the same folder and Git lock, even after a
    /// settings change. A restart can discard its workspace before the worker has stopped.
    pub(crate) fn reserve_clone(
        &self,
        id: &InstanceId,
        project: &ProjectId,
        url: &str,
        proposed: CloneLocation,
    ) -> Result<CloneLocation, StoreError> {
        self.transaction(|tx| {
            if let Some(saved) = location(tx, project, url)? {
                return Ok(saved);
            }
            let pending = tx
                .query_row(
                    "SELECT folder FROM local_clone_starts WHERE project_id=? AND url=? LIMIT 1",
                    params![project.as_str(), url],
                    OneValue::read::<String>,
                )
                .optional()?;
            let location = pending.map_or(proposed, |folder| CloneLocation::Folder(folder.into()));
            match &location {
                CloneLocation::Legacy => {
                    tx.execute(
                        "INSERT INTO local_clone_storage(project_id, url) VALUES(?, ?)",
                        params![project.as_str(), url],
                    )?;
                }
                CloneLocation::Folder(root) => {
                    tx.execute(
                        "INSERT INTO local_clone_starts(instance_id, project_id, url, folder)
                         VALUES (?, ?, ?, ?) ON CONFLICT(instance_id) DO NOTHING",
                        params![id.as_str(), project.as_str(), url, root.to_string_lossy()],
                    )?;
                }
            }
            Ok(location)
        })
    }

    pub(crate) fn starting_clone(&self, id: &InstanceId) -> Result<Option<StartingClone>, StoreError> {
        let c = Start::at(0);
        let sql = format!("SELECT {} FROM local_clone_starts WHERE instance_id=?", Start::LIST);
        Ok(lock(&self.reader)
            .query_row(&sql, [id.as_str()], |row| {
                Ok(StartingClone {
                    project: row.at::<String>(c.project_id)?.into(),
                    url: row.at(c.url)?,
                    root: row.at::<String>(c.folder)?.into(),
                })
            })
            .optional()?)
    }

    pub(crate) fn keep_clone(&self, id: &InstanceId) -> Result<(), StoreError> {
        self.transaction(|tx| Ok(clone_ready(tx, id)?))
    }
}

pub(in crate::store) fn clone_ready(conn: &Connection, id: &InstanceId) -> rusqlite::Result<()> {
    if conn.execute(
        "INSERT OR IGNORE INTO local_clone_storage(project_id, url, folder)
         SELECT project_id, url, folder FROM local_clone_starts WHERE instance_id=?",
        [id.as_str()],
    )? != 0
    {
        conn.execute(
            "DELETE FROM local_clone_starts WHERE (project_id, url) =
             (SELECT project_id, url FROM local_clone_starts WHERE instance_id=?)",
            [id.as_str()],
        )?;
    }
    Ok(())
}
