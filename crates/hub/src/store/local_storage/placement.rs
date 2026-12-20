use std::path::PathBuf;

use protocol::model::{InstanceId, WorkspaceId};
use protocol::worker::RepoSource;
use rusqlite::{Connection, OptionalExtension as _};

use crate::store::{ByColumn, Columns, Store, StoreError, columns, lock, required_json_at};

pub(in crate::store) fn place(conn: &Connection, workspace: &WorkspaceId) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO local_workspace_storage(workspace_id, folder, default_workspaces)
         SELECT ?, coalesce(folder, default_folder), CASE WHEN folder IS NULL THEN default_workspaces END
         FROM local_storage",
        [workspace.as_str()],
    )?;
    Ok(())
}

columns! {
    struct Placed { folder, default_workspaces, repo_source }
}

pub(crate) struct LocalPlacement {
    pub(crate) root: PathBuf,
    pub(crate) default_workspaces: Option<PathBuf>,
    pub(crate) source: RepoSource,
}

impl Store {
    pub(crate) fn local_placement(&self, id: &InstanceId) -> Result<Option<LocalPlacement>, StoreError> {
        let c = Placed::at(0);
        let sql = format!(
            "SELECT {} FROM local_workspace_storage s JOIN workspaces w ON w.id=s.workspace_id
             WHERE w.instance_id = ?",
            Placed::LIST
        );
        Ok(lock(&self.reader)
            .query_row(&sql, [id.as_str()], |row| {
                Ok(LocalPlacement {
                    root: row.at::<String>(c.folder)?.into(),
                    default_workspaces: row.at::<Option<String>>(c.default_workspaces)?.map(PathBuf::from),
                    source: required_json_at(row, c.repo_source)?,
                })
            })
            .optional()?)
    }
}
