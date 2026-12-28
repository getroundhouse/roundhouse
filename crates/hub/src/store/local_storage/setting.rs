use std::path::{Path, PathBuf};

use protocol::client::providers::{LocalStorage, StorageOutcome};
use rusqlite::{Connection, params};

use crate::store::{ByColumn, Columns, Store, StoreError, columns, lock};

columns! {
    struct Setting { default_folder, folder, revision, default_workspaces }
}

fn setting(conn: &Connection) -> rusqlite::Result<(LocalStorage, PathBuf)> {
    let c = Setting::at(0);
    conn.query_row(&format!("SELECT {} FROM local_storage", Setting::LIST), [], |row| {
        let default_folder: String = row.at(c.default_folder)?;
        let folder = row.at::<Option<String>>(c.folder)?.unwrap_or_else(|| default_folder.clone());
        let current = LocalStorage { folder, default_folder, revision: row.at(c.revision)?, problem: None };
        Ok((current, row.at::<String>(c.default_workspaces)?.into()))
    })
}

impl Store {
    /// Keep the exact worktree path from `ROUNDHOUSE_WORKSPACES`, including a nonstandard last component.
    pub(crate) fn local_defaults(&self, workspaces: &Path) -> Result<(), StoreError> {
        let folder = workspaces.parent().unwrap_or(workspaces);
        self.transaction(|tx| {
            tx.execute(
                "INSERT INTO local_storage(singleton, default_folder, default_workspaces) VALUES (1, ?1, ?2)
                 ON CONFLICT(singleton) DO UPDATE SET default_folder=?1, default_workspaces=?2
                 WHERE default_folder != ?1 OR default_workspaces != ?2",
                params![folder.to_string_lossy(), workspaces.to_string_lossy()],
            )?;
            Ok(())
        })
    }

    pub(crate) fn local_storage(&self) -> Result<(LocalStorage, PathBuf), StoreError> {
        Ok(setting(&lock(&self.reader))?)
    }

    pub(crate) fn save_storage(&self, folder: &str, expected: u64) -> Result<StorageOutcome, StoreError> {
        self.transaction(|tx| {
            let changed = tx.execute(
                "UPDATE local_storage SET folder=NULLIF(?1, default_folder), revision=revision+1 WHERE revision=?2",
                params![folder, expected],
            )?;
            let (storage, _) = setting(tx)?;
            Ok(if changed == 0 { StorageOutcome::Changed(storage) } else { StorageOutcome::Saved(storage) })
        })
    }
}
