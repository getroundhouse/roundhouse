use std::collections::BTreeMap;

use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::model::{ClientRequestId, HubSettings, Project, ProjectId, Repository, RepositoryId};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::hub_settings::hub_settings;
use super::super::{Columns, OneValue, Saved, Store, StoreError, lock};
use super::rows::{ProjectColumns, project_from_row, project_repositories};

pub(crate) struct AddedProject {
    pub project: Project,
    pub repositories: Vec<Repository>,
    pub settings: HubSettings,
}

fn already_added(conn: &Connection, request: &ClientRequestId) -> rusqlite::Result<Option<ProjectId>> {
    conn.query_row(
        "SELECT id FROM projects WHERE client_request_id = ?1
         UNION ALL SELECT project_id FROM repositories WHERE added_by = ?1",
        [request.as_str()],
        OneValue::read::<String>,
    )
    .optional()
    .map(|id| id.map(Into::into))
}

pub(super) fn project(conn: &Connection, id: &ProjectId) -> Result<Project, StoreError> {
    conn.query_row(
        &format!("SELECT {} FROM projects WHERE id = ?", ProjectColumns::LIST),
        [id.as_str()],
        project_from_row,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound { kind: "project", id: id.to_string() })
}

impl Store {
    pub(crate) fn project_added(&self, request: &ClientRequestId) -> Result<Option<ProjectId>, StoreError> {
        Ok(already_added(&lock(&self.reader), request)?)
    }

    /// A new project's request goes on its record. For an addition to an existing one the first new repository
    /// holds it. The rest either made it into the same transaction or none did.
    pub(crate) fn finish_project(
        &self,
        plan: &ProjectAdd,
        id: &ProjectId,
        repositories: &[Repository],
        qualified: &BTreeMap<RepositoryId, String>,
    ) -> Result<AddedProject, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let request = &plan.client_request_id;
        let earlier = already_added(&tx, request)?;
        let project_id = earlier.as_ref().unwrap_or(id);
        if earlier.is_none() {
            if let AddTo::New { name } = &plan.project {
                tx.execute(
                    "INSERT INTO projects (id,name,client_request_id,created_at_ms) VALUES (?,?,?,?)",
                    params![id.as_str(), name.trim(), request.as_str(), self.clock.now_ms()],
                )?;
            }
            if let AddTo::Edit { expected, .. } = &plan.project {
                super::archive::checked(&tx, id, *expected, false)?;
            } else if matches!(plan.project, AddTo::Existing { .. }) {
                super::archive::check_membership(&tx, id, None)?;
            }
            write_repositories(&tx, plan, id, repositories)?;
            if !matches!(plan.project, AddTo::New { .. }) && !repositories.is_empty() {
                tx.execute(
                    "UPDATE projects SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = ?",
                    [id.as_str()],
                )?;
            }
            if let AddTo::Edit { remove, .. } = &plan.project {
                super::archive::detach(&tx, id, remove)?;
            }
            for (repo, name) in qualified {
                tx.execute(
                    "UPDATE repositories SET short_name = name, name = ?1 WHERE id = ?2 AND project_id = ?3",
                    params![name, repo.as_str(), id.as_str()],
                )?;
            }
            if let Some(clones) = &plan.clones {
                tx.execute(
                    "UPDATE hub_settings SET clones = ?1 WHERE clones IS NOT ?1",
                    [serde_json::to_string(clones)?],
                )?;
            }
        }
        let project = project(&tx, project_id)?;
        let repositories = project_repositories(&tx, project_id)?;
        let settings = hub_settings(&tx)?;
        self.commit_rpc(tx, || Saved::Added(project_id.clone()))?;
        if earlier.is_none() {
            self.project_changes.send_replace(());
        }
        Ok(AddedProject { project, repositories, settings })
    }
}

fn write_repositories(
    tx: &Connection,
    plan: &ProjectAdd,
    id: &ProjectId,
    repositories: &[Repository],
) -> Result<(), StoreError> {
    let request = &plan.client_request_id;
    let first = tx.query_row(
        "SELECT coalesce(max(position)+1,0) FROM repositories WHERE project_id = ?",
        [id.as_str()],
        OneValue::read::<i64>,
    )?;
    let mut added_by = (!matches!(plan.project, AddTo::New { .. })).then(|| request.as_str());
    for ((position, repo), choice) in (first..).zip(repositories).zip(&plan.repositories) {
        let link = repo.link.link().map(serde_json::to_string).transpose()?;
        if let RepositoryChoice::SetUpFolder { repository: Some(existing), .. } = choice {
            let changed = tx.execute(
                "UPDATE repositories SET url = ?4, link = ?5, url_to_read = 0
                         WHERE id = ?1 AND project_id = ?2 AND path = ?3 AND (url IS NULL OR url = ?4)",
                params![
                    existing.as_str(),
                    id.as_str(),
                    repo.origin.checkout(),
                    repo.origin.url().map(protocol::model::RepoUrl::as_str),
                    link
                ],
            )?;
            if changed != 1 {
                return Err(StoreError::NotFound { kind: "local repository", id: existing.to_string() });
            }
            continue;
        }
        if tx.execute(
            "UPDATE repositories SET detached = 0, name = ?3, short_name = NULL, path = ?4,
                    url = ?5, link = ?6, url_to_read = 0
             WHERE id = ?1 AND project_id = ?2 AND detached = 1",
            params![
                repo.id.as_str(),
                id.as_str(),
                repo.name,
                repo.origin.checkout(),
                repo.origin.url().map(protocol::model::RepoUrl::as_str),
                link,
            ],
        )? == 1
        {
            continue;
        }
        tx.execute(
            "INSERT INTO repositories (id,project_id,position,added_by,name,path,url,link)
                     VALUES (?,?,?,?,?,?,?,?)",
            params![
                repo.id.as_str(),
                id.as_str(),
                position,
                added_by.take(),
                repo.name,
                repo.origin.checkout(),
                repo.origin.url().map(protocol::model::RepoUrl::as_str),
                link,
            ],
        )?;
    }
    Ok(())
}
