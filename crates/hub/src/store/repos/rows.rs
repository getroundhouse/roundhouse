use std::collections::BTreeSet;

use protocol::model::{Linking, Repo, RepoId, RepoLink, RepoOrigin, RepoUrl, ToolServerId};
use rusqlite::types::Type;
use rusqlite::{OptionalExtension, Row, params};

use super::super::{At, ByColumn, Column, Columns, Store, StoreError, columns, json_at, lock, rev_of};

columns! {
    pub(in super::super) struct RepoColumns {
        id,
        name,
        path,
        url,
        link,
        created_at_ms,
        tool_servers = "(SELECT json_group_array(s.id) FROM tool_servers AS s WHERE s.projects = 'every' OR (s.projects = 'only' AND EXISTS (SELECT 1 FROM project_tool_servers AS p WHERE p.server_id = s.id AND p.repo_id = repos.id)))",
        rev,
    }
}

/// Its checkout, with the address a worker read from it where one has, or the address it was added by, for one added
/// only by its link. Its tool servers are those every project has, and those that name projects and that
/// `project_tool_servers` has a row of it for. One whose projects only a newer build knows is on no project's list,
/// whatever rows it has, as [`InProjects`](crate::store::InProjects) reads it.
pub(in super::super) fn repo_from_row(row: &Row) -> rusqlite::Result<Repo> {
    let c = RepoColumns::at(0);
    let path = row.at::<Option<String>>(c.path)?;
    let url = row.at::<Option<String>>(c.url)?.map(|url| url_at(c.url, url)).transpose()?;
    let link = linking(url.as_ref(), json_at(row, c.link)?);
    let origin = match (path, url) {
        (Some(path), Some(url)) => RepoOrigin::Linked { path, url },
        (Some(path), None) => RepoOrigin::Checkout { path },
        (None, Some(url)) => RepoOrigin::Remote { url },
        // Neither, which no build writes.
        (None, None) => RepoOrigin::Unknown,
    };
    Ok(Repo {
        id: row.at::<String>(c.id)?.into(),
        name: row.at(c.name)?,
        origin,
        link,
        created_at_ms: row.at(c.created_at_ms)?,
        tool_servers: Some(json_at::<BTreeSet<ToolServerId>>(row, c.tool_servers)?.unwrap_or_default()),
        rev: rev_of(row, c.rev)?,
    })
}

/// One on github.com with no link is linked once GitHub says which repository it is, and one anywhere else is linked by
/// its address as it's read, so a row with an address and neither was changed by hand.
fn linking(url: Option<&RepoUrl>, link: Option<RepoLink>) -> Linking {
    if let Some(link) = link {
        return Linking::Linked { link };
    }
    match url.and_then(RepoUrl::on_github) {
        Some(repository) => Linking::NotLinked { repository },
        None => Linking::NoAddress,
    }
}

/// One holding a credential is refused as a row that can't be read, though only a database changed by hand could hold
/// one.
fn url_at(column: Column, url: String) -> rusqlite::Result<RepoUrl> {
    RepoUrl::try_from(url).map_err(|e| column.unreadable(Type::Text, Box::new(e)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoToRead {
    pub id: RepoId,
    pub name: String,
    pub checkout: String,
}

impl Store {
    /// Adding one whose checkout is there already returns the first record, whose address is then to be read again.
    pub fn add_repo(&self, id: &RepoId, name: &str, checkout: &str, created_at_ms: i64) -> Result<Repo, StoreError> {
        let conn = lock(&self.writer);
        conn.execute(
            "INSERT INTO repos (id, name, path, created_at_ms) VALUES (?, ?, ?, ?)
                 ON CONFLICT (path) DO UPDATE SET url_to_read = 1",
            params![id.as_str(), name, checkout, created_at_ms],
        )?;
        conn.query_row(&format!("SELECT {} FROM repos WHERE path = ?", RepoColumns::LIST), [checkout], repo_from_row)
            .map_err(StoreError::from)
    }

    /// The repositories, in the order [`Repo::by_name`] gives them.
    pub fn list_repos(&self) -> Result<Vec<Repo>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement =
            conn.prepare_cached(&format!("SELECT {} FROM repos ORDER BY name, id", RepoColumns::LIST))?;
        let rows = statement.query_map([], repo_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn get_repo(&self, id: &RepoId) -> Result<Repo, StoreError> {
        lock(&self.reader)
            .query_row(&format!("SELECT {} FROM repos WHERE id = ?", RepoColumns::LIST), [id.as_str()], repo_from_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "repository", id: id.to_string() })
    }

    /// By name.
    pub fn repos_to_read(&self) -> Result<Vec<RepoToRead>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct ToRead { id, name, path }
        }
        let c = ToRead::at(0);
        let mut statement =
            conn.prepare_cached(&format!("SELECT {} FROM repos WHERE url_to_read = 1 ORDER BY name", ToRead::LIST))?;
        let rows = statement.query_map([], |row| {
            Ok(RepoToRead { id: row.at::<String>(c.id)?.into(), name: row.at(c.name)?, checkout: row.at(c.path)? })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    /// Records the address read from `checkout`, only if its address is to be read and that's its checkout. Returns the
    /// record if that changed it. Either way its address isn't to be read again, so a second answer to the same ask
    /// changes nothing. Another address than it had takes the link with it: one off github.com is its link at once, and
    /// one on it is linked once GitHub says which repository it names.
    pub fn read_repo_url(
        &self,
        id: &RepoId,
        checkout: &str,
        url: Option<&RepoUrl>,
    ) -> Result<Option<Repo>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let was_to_read = tx.execute(
            "UPDATE repos SET url_to_read = 0 WHERE id = ? AND path = ? AND url_to_read = 1",
            params![id.as_str(), checkout],
        )?;
        let link = match url {
            Some(url) if url.on_github().is_none() => {
                Some(serde_json::to_string(&RepoLink::Plain { url: url.clone() })?)
            }
            Some(_) | None => None,
        };
        let changed = was_to_read > 0
            && tx.execute(
                "UPDATE repos SET url = ?2, link = ?3 WHERE id = ?1 AND url IS NOT ?2",
                params![id.as_str(), url.map(RepoUrl::as_str), link],
            )? > 0;
        let repo = if changed {
            let select = format!("SELECT {} FROM repos WHERE id = ?", RepoColumns::LIST);
            Some(tx.query_row(&select, [id.as_str()], repo_from_row)?)
        } else {
            None
        };
        tx.commit()?;
        Ok(repo)
    }
}
