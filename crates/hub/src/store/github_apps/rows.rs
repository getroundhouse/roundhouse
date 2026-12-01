use protocol::client::github_apps::GithubManifestCode;
use protocol::model::{GithubApp, GithubAppId, Rev};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::super::{ByColumn, Columns, Store, StoreError, columns, current_rev, lock, rev_of};
use crate::login_files::LoginFile;

columns! {
    struct AppColumns { id, rev, key_file }
}

/// What GitHub says of it, its slug, name and owner, is kept as an observation.
#[derive(Clone, Copy)]
pub(crate) struct GithubAppMaking<'a> {
    pub(crate) id: GithubAppId,
    pub(crate) key: &'a LoginFile,
    /// What GitHub made it from, which it takes only once.
    pub(crate) made_from: &'a GithubManifestCode,
}

/// The file is `None` for a row that names a file the hub doesn't make.
fn app_at(row: &Row<'_>) -> rusqlite::Result<(GithubApp, Option<LoginFile>)> {
    let c = AppColumns::at(0);
    let id = GithubAppId::new(row.at(c.id)?);
    let app = GithubApp { id, rev: rev_of(row, c.rev)? };
    Ok((app, LoginFile::parse(&row.at::<String>(c.key_file)?)))
}
/// Oldest first.
pub(in super::super) fn github_apps(conn: &Connection) -> rusqlite::Result<Vec<GithubApp>> {
    let mut statement = conn.prepare_cached(&format!("SELECT {} FROM github_apps ORDER BY rowid", AppColumns::LIST))?;
    statement.query_map([], |row| app_at(row).map(|(app, _)| app))?.collect()
}

fn row_of(conn: &Connection, id: GithubAppId) -> rusqlite::Result<Option<(GithubApp, Option<LoginFile>)>> {
    conn.query_row(&format!("SELECT {} FROM github_apps WHERE id = ?", AppColumns::LIST), [id.get()], app_at).optional()
}

impl Store {
    pub(crate) fn github_app(&self, id: GithubAppId) -> Result<Option<GithubApp>, StoreError> {
        Ok(row_of(&lock(&self.reader), id)?.map(|(app, _)| app))
    }

    pub(crate) fn github_app_made_from(&self, code: &GithubManifestCode) -> Result<Option<GithubApp>, StoreError> {
        let conn = lock(&self.reader);
        let found = conn.query_row(
            &format!("SELECT {} FROM github_apps WHERE made_from = ?", AppColumns::LIST),
            [code.as_str()],
            app_at,
        );
        Ok(found.optional()?.map(|(app, _)| app))
    }

    /// The file is `None` for one the hub doesn't make. Refused when there's no such app.
    pub(crate) fn github_app_key(&self, id: GithubAppId) -> Result<(GithubApp, Option<LoginFile>), StoreError> {
        let found = row_of(&lock(&self.reader), id)?;
        found.ok_or_else(|| StoreError::NotFound { kind: "app of your own", id: id.to_string() })
    }

    /// The key file each GitHub app names, for the hub to make the files and the rows agree as it starts.
    pub(crate) fn github_app_keys(&self) -> Result<Vec<(GithubAppId, Option<LoginFile>)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!("SELECT {} FROM github_apps", AppColumns::LIST))?;
        let rows = statement.query_map([], |row| app_at(row).map(|(app, file)| (app.id, file)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Its key is in `making.key` already. On disk before this returns, so a key the hub has said it holds isn't lost
    /// to a power cut.
    pub(crate) fn make_github_app(&self, making: &GithubAppMaking<'_>) -> Result<GithubApp, StoreError> {
        let GithubAppMaking { id, key, made_from } = *making;
        self.lasting(|tx| {
            tx.execute(
                "INSERT INTO github_apps (id, key_file, made_from) VALUES (?, ?, ?)",
                params![id.get(), key.as_str(), made_from.as_str()],
            )?;
            Ok(row_of(tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?.0)
        })
    }

    /// Removes the app, whose key the hub has let go of already. `None` when there was no such app.
    pub(crate) fn remove_github_app(&self, id: GithubAppId) -> Result<Option<Rev>, StoreError> {
        let conn = lock(&self.writer);
        if conn.execute("DELETE FROM github_apps WHERE id = ?", [id.get()])? == 0 {
            return Ok(None);
        }
        Ok(Some(current_rev(&conn)?))
    }
}
