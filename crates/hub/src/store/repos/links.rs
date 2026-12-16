use std::collections::BTreeSet;

use protocol::model::{
    GithubRepositoryId, GithubRepositoryName, Project, ProjectId, RepoLink, RepoUrl, Repository, RepositoryId,
};
use rusqlite::params;

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, json_at, lock};
use super::rows::{ProjectColumns, RepositoryColumns, project_from_row, repository_from_row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoToLink {
    pub id: RepositoryId,
    pub url: RepoUrl,
    pub repository: GithubRepositoryName,
}

impl Store {
    pub fn repos_to_link(&self) -> Result<Vec<RepoToLink>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct ToLink { id, url }
        }
        let c = ToLink::at(0);
        let select =
            format!("SELECT {} FROM repositories WHERE link IS NULL AND url IS NOT NULL ORDER BY name", ToLink::LIST);
        let mut statement = conn.prepare_cached(&select)?;
        let rows = statement.query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.url)?)))?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        // An address that can't be one is refused as its record is read, so it's left unlinked here.
        let to_link = rows.into_iter().filter_map(|(id, url)| {
            let url = RepoUrl::try_from(url).ok()?;
            Some(RepoToLink { id: id.into(), repository: url.on_github()?, url })
        });
        Ok(to_link.collect())
    }

    /// Links the repository only if it isn't linked and its address is still `url`, the one it was found by, so a link
    /// found as the checkout is added again from another address is dropped. Returns its record if that changed it.
    pub fn link_repo(
        &self,
        id: &RepositoryId,
        url: &RepoUrl,
        link: &RepoLink,
    ) -> Result<Option<Repository>, StoreError> {
        let conn = lock(&self.writer);
        let linked = conn.execute(
            "UPDATE repositories SET link = ?3 WHERE id = ?1 AND url = ?2 AND link IS NULL",
            params![id.as_str(), url.as_str(), serde_json::to_string(link)?],
        )?;
        changed_repository(&conn, id, linked)
    }

    /// Each once.
    pub fn github_links(&self) -> Result<BTreeSet<GithubRepositoryId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached("SELECT link FROM repositories WHERE link IS NOT NULL")?;
        let links = statement.query_map([], |row| json_at::<RepoLink>(row, OneValue))?;
        let mut ids = BTreeSet::new();
        for link in links {
            if let Some(RepoLink::Github { id, .. }) = link? {
                ids.insert(id);
            }
        }
        Ok(ids)
    }
}

impl Store {
    /// Adds a linked repository with no checkout on the hub's machine. Adding one already linked the same way, with no
    /// checkout, returns the first record, unchanged.
    pub fn add_linked_project(
        &self,
        id: &ProjectId,
        repository_id: &RepositoryId,
        name: &str,
        url: &RepoUrl,
        link: &RepoLink,
        created_at_ms: i64,
    ) -> Result<Project, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let select = format!(
            "SELECT {} FROM projects WHERE EXISTS (SELECT 1 FROM repositories WHERE project_id = projects.id AND position = 0 AND path IS NULL) ORDER BY rowid",
            ProjectColumns::LIST
        );
        let held = tx.prepare(&select)?.query_map([], project_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(held) = held.into_iter().find(|held| held.link.link().is_some_and(|held| same(held, link))) {
            return Ok(held);
        }
        tx.execute(
            "INSERT INTO projects (id,name,created_at_ms) VALUES (?,?,?)",
            params![id.as_str(), name, created_at_ms],
        )?;
        tx.execute(
            "INSERT INTO repositories (id,project_id,position,name,url,link) VALUES (?,?,0,?,?,?)",
            params![repository_id.as_str(), id.as_str(), name, url.as_str(), serde_json::to_string(link)?],
        )?;
        let select = format!("SELECT {} FROM projects WHERE id = ?", ProjectColumns::LIST);
        let repo = tx.query_row(&select, [id.as_str()], project_from_row)?;
        tx.commit()?;
        self.project_changes.send_replace(());
        Ok(repo)
    }
}

/// Whether two links name the same repository, which for GitHub is its ID, however it was found.
fn same(held: &RepoLink, link: &RepoLink) -> bool {
    match (held, link) {
        (RepoLink::Github { id: held, .. }, RepoLink::Github { id, .. }) => held == id,
        (RepoLink::Plain { url: held }, RepoLink::Plain { url }) => held == url,
        (RepoLink::Github { .. } | RepoLink::Plain { .. } | RepoLink::Unknown, _) => false,
    }
}

fn changed_repository(
    conn: &rusqlite::Connection,
    id: &RepositoryId,
    changed: usize,
) -> Result<Option<Repository>, StoreError> {
    if changed == 0 {
        return Ok(None);
    }
    let select = format!("SELECT {} FROM repositories WHERE id = ?", RepositoryColumns::LIST);
    Ok(Some(conn.query_row(&select, [id.as_str()], repository_from_row)?))
}
