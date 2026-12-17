//! Archived workspaces keep their repository ID. Only membership in the active project changes.
use protocol::model::{Project, ProjectId, Repository, RepositoryId, Rev, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::{Connection, params};

use super::add::project;
use super::rows::project_repositories;
use crate::store::workspaces::workspace_on;
use crate::store::{Store, StoreError, lock, text_of};

const CHANGED: StoreError = StoreError::ArchiveBlocked("The project changed. Check it and try again.");

pub(in crate::store) fn check_membership(
    conn: &Connection,
    id: &ProjectId,
    repository: Option<&RepositoryId>,
) -> Result<(), StoreError> {
    let active = conn
        .prepare_cached(
            "SELECT 1 FROM projects p JOIN repositories r ON p.id = r.project_id
         WHERE p.id = ?1 AND p.archived IS NULL AND NOT r.detached AND
               ((?2 IS NULL AND r.position = 0) OR r.id = ?2)",
        )?
        .exists(params![id.as_str(), repository.map(RepositoryId::as_str)])?;
    if !active {
        return Err(StoreError::ArchiveBlocked("Restore the project and its repository first."));
    }
    Ok(())
}

pub(super) fn checked(conn: &Connection, id: &ProjectId, rev: Rev, archived: bool) -> Result<Project, StoreError> {
    let current = project(conn, id)?;
    if current.archived_at_ms.is_some() != archived || current.rev != rev {
        return Err(CHANGED);
    }
    Ok(current)
}

pub(super) fn inactive(conn: &Connection, id: &ProjectId, repository: Option<&RepositoryId>) -> Result<(), StoreError> {
    if conn
        .prepare_cached(
            "SELECT 1 FROM workspaces WHERE project_id = ?1 AND status != ?2
         AND (?3 IS NULL OR repository_id = ?3 OR repository_id IS NULL)",
        )?
        .exists(params![id.as_str(), text_of(&WorkspaceStatus::Archived), repository.map(RepositoryId::as_str)])?
    {
        return Err(StoreError::ArchiveBlocked("A workspace is still active. Try again."));
    }
    Ok(())
}

pub(super) fn detach(conn: &Connection, id: &ProjectId, remove: &[RepositoryId]) -> Result<(), StoreError> {
    for repo in remove {
        inactive(conn, id, Some(repo))?;
        if conn.execute(
            "UPDATE repositories SET detached = 1 WHERE project_id = ? AND id = ? AND detached = 0",
            params![id.as_str(), repo.as_str()],
        )? != 1
        {
            return Err(CHANGED);
        }
    }
    // Older clients and workspace starts without a repository use position zero.
    let first: Option<i64> = conn.query_row(
        "SELECT min(position) FROM repositories WHERE project_id = ? AND NOT detached",
        [id.as_str()],
        crate::store::OneValue::read,
    )?;
    let first = first.ok_or(StoreError::ArchiveBlocked("A project needs at least one repository."))?;
    if first != 0 {
        conn.execute(
            "UPDATE repositories SET position = (SELECT max(position)+1 FROM repositories WHERE project_id = ?1)
             WHERE project_id = ?1 AND position = 0",
            [id.as_str()],
        )?;
        conn.execute(
            "UPDATE repositories SET position = 0 WHERE project_id = ? AND position = ?",
            params![id.as_str(), first],
        )?;
    }
    Ok(())
}

impl Store {
    pub(crate) fn set_archived(&self, id: &ProjectId, expected: Rev, archived: bool) -> Result<Project, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        checked(&tx, id, expected, !archived)?;
        inactive(&tx, id, None)?;
        tx.execute(
            "UPDATE projects SET archived = ? WHERE id = ?",
            params![archived.then(|| self.clock.now_ms()), id.as_str()],
        )?;
        let result = project(&tx, id)?;
        tx.commit()?;
        self.project_changes.send_replace(());
        Ok(result)
    }

    /// Restore only the parts the person agreed to bring back. Never attach an arbitrary repository.
    pub(crate) fn restore_membership(
        &self,
        id: &WorkspaceId,
        expected: Rev,
        project_rev: Rev,
        repository: Option<&RepositoryId>,
    ) -> Result<(Project, Vec<Repository>), StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let Workspace { project_id, repository_id, status, rev, .. } = workspace_on(&tx, id)?;
        if rev != expected || status != WorkspaceStatus::Archived || project(&tx, &project_id)?.rev != project_rev {
            return Err(CHANGED);
        }
        if let Some(repo) = repository
            && (Some(repo) != repository_id.as_ref()
                || tx.execute(
                    "UPDATE repositories SET detached = 0 WHERE project_id = ? AND id = ? AND detached = 1",
                    params![project_id.as_str(), repo.as_str()],
                )? != 1)
        {
            return Err(CHANGED);
        }
        tx.execute("UPDATE projects SET archived = NULL WHERE id = ?", [project_id.as_str()])?;
        check_membership(&tx, &project_id, repository_id.as_ref())?;
        let result = (project(&tx, &project_id)?, project_repositories(&tx, &project_id)?);
        tx.commit()?;
        self.project_changes.send_replace(());
        Ok(result)
    }
}
