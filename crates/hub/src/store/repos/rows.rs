use std::collections::BTreeSet;

use protocol::model::{
    AwsRole, Linking, Project, ProjectId, RepoLink, RepoOrigin, RepoUrl, Repository, RepositoryId, ToolServerId,
    WorkspaceScripts,
};
use protocol::worker::reads::ProjectSummary;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::super::{At, ByColumn, Column, Columns, OneValue, Store, StoreError, columns, json_at, lock, rev_of};

columns! {
    pub(in super::super) struct ProjectColumns {
        archived,
        id,
        name,
        github_account,
        path = "(SELECT path FROM repositories WHERE project_id = projects.id AND position = 0)",
        url = "(SELECT url FROM repositories WHERE project_id = projects.id AND position = 0)",
        link = "(SELECT link FROM repositories WHERE project_id = projects.id AND position = 0)",
        created_at_ms,
        workspace_scripts,
        machines = "(SELECT json_group_object(provider,json(settings)) FROM project_machines WHERE project_id=projects.id)",
        images = "(SELECT json_group_array(json(details)) FROM (SELECT details FROM project_image_history WHERE project_id=projects.id ORDER BY started DESC,sequence DESC))",
        tool_servers = "(SELECT json_group_array(s.id) FROM tool_servers AS s WHERE s.projects = 'every' OR (s.projects = 'only' AND EXISTS (SELECT 1 FROM project_tool_servers AS p WHERE p.server_id = s.id AND p.project_id = projects.id)))",
        rev,
    }
}

/// Its checkout, with the address a worker read from it where one has, or the address it was added by, for one added
/// only by its link. Its tool servers are those every project has, and those that name projects and that
/// `project_tool_servers` has a row of it for. One whose projects only a newer build knows is on no project's list,
/// whatever rows it has, as [`InProjects`](crate::store::InProjects) reads it.
pub(in super::super) fn project_from_row(row: &Row) -> rusqlite::Result<Project> {
    let c = ProjectColumns::at(0);
    let (origin, link) = address(row, c.path, c.url, c.link)?;
    Ok(Project {
        archived_at_ms: row.at(c.archived)?,
        id: row.at::<String>(c.id)?.into(),
        name: row.at(c.name)?,
        github_account: row.at::<Option<String>>(c.github_account)?.map(Into::into),
        origin,
        link,
        created_at_ms: row.at(c.created_at_ms)?,
        workspace_scripts: json_at(row, c.workspace_scripts)?,
        machines: json_at(row, c.machines)?.unwrap_or_default(),
        images: json_at(row, c.images)?.unwrap_or_default(),
        tool_servers: Some(json_at::<BTreeSet<ToolServerId>>(row, c.tool_servers)?.unwrap_or_default()),
        rev: rev_of(row, c.rev)?,
    })
}

columns! {
    pub(in super::super) struct RepositoryColumns { detached, id,project_id,name,short_name,path,url,link,rev }
}

pub(in super::super) fn repository_from_row(row: &Row) -> rusqlite::Result<Repository> {
    let c = RepositoryColumns::at(0);
    let (origin, link) = address(row, c.path, c.url, c.link)?;
    Ok(Repository {
        detached: row.at(c.detached)?,
        id: row.at::<String>(c.id)?.into(),
        project_id: row.at::<String>(c.project_id)?.into(),
        short_name: row.at(c.short_name)?,
        name: row.at(c.name)?,
        origin,
        link,
        rev: rev_of(row, c.rev)?,
    })
}

fn address(row: &Row, path: Column, url: Column, link: Column) -> rusqlite::Result<(RepoOrigin, Linking)> {
    let path = row.at::<Option<String>>(path)?;
    let url = row.at::<Option<String>>(url)?.map(|text| url_at(url, text)).transpose()?;
    let link = linking(url.as_ref(), json_at(row, link)?);
    let origin = match (path, url) {
        (Some(path), Some(url)) => RepoOrigin::Linked { path, url },
        (Some(path), None) => RepoOrigin::Checkout { path },
        (None, Some(url)) => RepoOrigin::Remote { url },
        (None, None) => RepoOrigin::Unknown,
    };
    Ok((origin, link))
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
    pub id: RepositoryId,
    pub name: String,
    pub checkout: String,
}

pub(super) fn project_repositories(conn: &rusqlite::Connection, id: &ProjectId) -> Result<Vec<Repository>, StoreError> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {} FROM repositories WHERE project_id = ? ORDER BY position",
        RepositoryColumns::LIST
    ))?;
    Ok(stmt.query_map([id.as_str()], repository_from_row)?.collect::<rusqlite::Result<_>>()?)
}

pub(crate) struct ProjectNames {
    pub project: ProjectSummary,
    pub repositories: Vec<(RepositoryId, String)>,
}

impl Store {
    /// Adding one whose checkout is there already returns the first record, whose address is then to be read again.
    #[cfg(any(test, feature = "testing"))]
    pub fn add_project(
        &self,
        id: &ProjectId,
        repository_id: &RepositoryId,
        name: &str,
        checkout: &str,
        created_at_ms: i64,
    ) -> Result<Project, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let existing = tx
            .query_row(
                "SELECT project_id FROM repositories WHERE path = ? AND position = 0 ORDER BY rowid LIMIT 1",
                [checkout],
                super::super::OneValue::read::<String>,
            )
            .optional()?;
        let project_id = existing.as_deref().unwrap_or(id.as_str());
        if existing.is_some() {
            tx.execute("UPDATE repositories SET url_to_read = 1 WHERE project_id = ? AND position = 0", [project_id])?;
        } else {
            tx.execute(
                "INSERT INTO projects (id,name,created_at_ms) VALUES (?,?,?)",
                params![project_id, name, created_at_ms],
            )?;
            tx.execute(
                "INSERT INTO repositories (id,project_id,position,name,path,url_to_read) VALUES (?,?,0,?,?,1)",
                params![repository_id.as_str(), project_id, name, checkout],
            )?;
        }
        let project = tx.query_row(
            &format!("SELECT {} FROM projects WHERE id = ?", ProjectColumns::LIST),
            [project_id],
            project_from_row,
        )?;
        tx.commit()?;
        if existing.is_none() {
            self.project_changes.send_replace(());
        }
        Ok(project)
    }

    pub(crate) fn project_names(&self) -> Result<Vec<ProjectNames>, StoreError> {
        columns! { struct Names { project = "p.id", name = "p.name", repository = "r.id", folder = "r.name" } }
        let conn = lock(&self.reader);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {} FROM projects p JOIN repositories r ON p.id = r.project_id WHERE p.archived IS NULL AND r.detached = 0 ORDER BY p.name, p.id, r.position",
            Names::LIST
        ))?;
        let c = Names::at(0);
        let mut projects: Vec<ProjectNames> = Vec::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = ProjectId::from(row.at::<String>(c.project)?);
            let repository = (RepositoryId::from(row.at::<String>(c.repository)?), row.at(c.folder)?);
            if let Some(last) = projects.last_mut()
                && last.project.id == id
            {
                last.repositories.push(repository);
            } else {
                let project = ProjectSummary { id, name: row.at(c.name)? };
                projects.push(ProjectNames { project, repositories: vec![repository] });
            }
        }
        Ok(projects)
    }

    /// The projects, in the order [`Project::by_name`] gives them.
    pub fn list_projects(&self) -> Result<Vec<Project>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM projects WHERE archived IS NULL ORDER BY name, id",
            ProjectColumns::LIST
        ))?;
        let rows = statement.query_map([], project_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub(crate) fn has_project(&self, id: &ProjectId) -> Result<bool, StoreError> {
        Ok(lock(&self.reader).prepare_cached("SELECT 1 FROM projects WHERE id = ?")?.exists([id.as_str()])?)
    }

    pub(crate) fn save_workspace_scripts(
        tx: &rusqlite::Transaction<'_>,
        request: &protocol::client::machines::SaveWorkspaceScripts,
    ) -> Result<Option<Project>, StoreError> {
        let json = serde_json::to_string(&request.scripts)?;
        let save = "UPDATE projects SET workspace_scripts=?, name=name WHERE id=? AND rev=?";
        if tx.execute(save, params![json, request.project.as_str(), request.expected.get()])? == 0 {
            return Ok(None);
        }
        super::add::project(tx, &request.project).map(Some)
    }

    pub(crate) fn workspace_scripts(&self, id: &ProjectId) -> Result<(String, WorkspaceScripts), StoreError> {
        columns! {struct Fields {name, workspace_scripts}}
        let c = Fields::at(0);
        let query = format!("SELECT {} FROM projects WHERE id = ?", Fields::LIST);
        lock(&self.reader)
            .query_row(&query, [id.as_str()], |row| {
                Ok((row.at(c.name)?, json_at(row, c.workspace_scripts)?.unwrap_or_default()))
            })
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "project", id: id.to_string() })
    }

    /// `None` when the project's role isn't the one expected.
    pub(crate) fn save_aws_role(
        tx: &rusqlite::Transaction<'_>,
        request: &protocol::client::aws::SaveAwsRole,
    ) -> Result<Option<Project>, StoreError> {
        if role_of(tx, &request.project).optional()?.as_ref() != Some(&request.expected) {
            return Ok(None);
        }
        let json = request.role.as_ref().map(serde_json::to_string).transpose()?;
        let save = "UPDATE projects SET aws_role=?1, name=name WHERE id=?2 AND aws_role IS NOT ?1";
        tx.execute(save, params![json, request.project.as_str()])?;
        super::add::project(tx, &request.project).map(Some)
    }

    pub fn aws_role(&self, project: &ProjectId) -> Result<Option<AwsRole>, StoreError> {
        role_of(&lock(&self.reader), project)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "project", id: project.to_string() })
    }

    /// What the project's workspaces on Local use. `None` leaves them the machine's AWS login.
    pub(crate) fn aws_role_on_local(&self, project: &ProjectId) -> Result<Option<AwsRole>, StoreError> {
        let chosen: bool =
            lock(&self.reader).query_row("SELECT local_project_aws FROM hub_settings", [], OneValue::read)?;
        if chosen { self.aws_role(project) } else { Ok(None) }
    }

    pub fn get_project(&self, id: &ProjectId) -> Result<Project, StoreError> {
        super::add::project(&lock(&self.reader), id)
    }

    pub fn list_repositories(&self) -> Result<Vec<Repository>, StoreError> {
        let conn = lock(&self.reader);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {} FROM repositories ORDER BY project_id, position",
            RepositoryColumns::LIST
        ))?;
        Ok(stmt.query_map([], repository_from_row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn repositories_in(&self, project: &ProjectId) -> Result<Vec<Repository>, StoreError> {
        project_repositories(&lock(&self.reader), project)
    }

    /// A client from before a workspace named its repository sees only the first one.
    pub fn repository_in(&self, project: &ProjectId, chosen: Option<&RepositoryId>) -> Result<Repository, StoreError> {
        let select = format!(
            "SELECT {} FROM repositories WHERE project_id = ?1 AND
            ((?2 IS NULL AND position = 0) OR id = ?2)",
            RepositoryColumns::LIST
        );
        lock(&self.reader)
            .query_row(&select, params![project.as_str(), chosen.map(RepositoryId::as_str)], repository_from_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound {
                kind: "repository",
                id: chosen.map_or_else(|| project.to_string(), ToString::to_string),
            })
    }

    /// By name.
    pub fn repos_to_read(&self) -> Result<Vec<RepoToRead>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct ToRead { id, name, path }
        }
        let c = ToRead::at(0);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM repositories WHERE url_to_read = 1 ORDER BY name",
            ToRead::LIST
        ))?;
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
        id: &RepositoryId,
        checkout: &str,
        url: Option<&RepoUrl>,
    ) -> Result<Option<Repository>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let was_to_read = tx.execute(
            "UPDATE repositories SET url_to_read = 0 WHERE id = ? AND path = ? AND url_to_read = 1",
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
                "UPDATE repositories SET url = ?2, link = ?3 WHERE id = ?1 AND url IS NOT ?2",
                params![id.as_str(), url.map(RepoUrl::as_str), link],
            )? > 0;
        let repo = if changed {
            let select = format!("SELECT {} FROM repositories WHERE id = ?", RepositoryColumns::LIST);
            Some(tx.query_row(&select, [id.as_str()], repository_from_row)?)
        } else {
            None
        };
        tx.commit()?;
        Ok(repo)
    }
}

/// Finds no row for a project that isn't there.
fn role_of(conn: &Connection, project: &ProjectId) -> rusqlite::Result<Option<AwsRole>> {
    columns! { struct Fields { aws_role } }
    let c = Fields::at(0);
    let query = format!("SELECT {} FROM projects WHERE id = ?", Fields::LIST);
    conn.query_row(&query, [project.as_str()], |row| json_at(row, c.aws_role))
}
