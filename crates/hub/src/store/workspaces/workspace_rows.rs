use protocol::model::{
    BranchName, ClientRequestId, GithubRepositoryName, IssueNumber, PORTS_PER_WORKSPACE, ProjectId, PullRequestLinked,
    Rev, SetupStatus, Title, Workspace, WorkspaceId, WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

use super::super::instances::{InstanceStage, record_instance};
use super::super::made::{Made, inserted, made_by};
use super::super::started_by::{started_by_at, started_by_column};
use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, json_at, lock, rev_of, text_at, text_of};

const FIRST_PORT_BASE: u16 = 55_000;

/// Its record says so from when it's asked until it's done, or until it's put back as it was, when it can't be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Archive,
    Restore,
}

impl Move {
    pub fn before(self) -> WorkspaceStatus {
        match self {
            Move::Archive => WorkspaceStatus::Ready,
            Move::Restore => WorkspaceStatus::Archived,
        }
    }

    pub fn during(self) -> WorkspaceStatus {
        match self {
            Move::Archive => WorkspaceStatus::Archiving,
            Move::Restore => WorkspaceStatus::Restoring,
        }
    }

    pub fn after(self) -> WorkspaceStatus {
        match self {
            Move::Archive => WorkspaceStatus::Archived,
            Move::Restore => WorkspaceStatus::Ready,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    /// It was refused, or failed, so the workspace is as it was before.
    PutBack,
}

columns! {
    pub(in super::super) struct WorkspaceColumns {
        id, project_id, repository_id, name, branch, base_ref, path, status, provider, instance_id, created_at_ms, archived_at_ms, setup,
        port_base, title, title_source, pull_request_link, user_active_at_ms, comment_draft, pull_request_branch,
        started_by,
    } then {
        rev,
    }
    written as WorkspaceValues with { client_request_id, repo_source, worker_environment }, updatable
}

/// The workspace's record as `conn` reads it, so inside a change its revision is that change's.
pub(in super::super) fn workspace_on(conn: &Connection, id: &WorkspaceId) -> Result<Workspace, StoreError> {
    conn.query_row(
        &format!("SELECT {} FROM workspaces WHERE id = ?", WorkspaceColumns::LIST),
        [id.as_str()],
        workspace_from_row,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound { kind: "workspace", id: id.to_string() })
}

pub(in super::super) fn workspace_from_row(row: &Row) -> rusqlite::Result<Workspace> {
    let c = WorkspaceColumns::at(0);
    Ok(Workspace {
        id: row.at::<String>(c.id)?.into(),
        repository_id: row.at::<Option<String>>(c.repository_id)?.map(Into::into),
        project_id: row.at::<String>(c.project_id)?.into(),
        name: row.at(c.name)?,
        branch: row.at::<String>(c.branch)?.into(),
        base_ref: row.at(c.base_ref)?,
        path: row.at(c.path)?,
        status: text_at(row, c.status)?,
        provider: row.at::<String>(c.provider)?.into(),
        instance_id: row.at::<String>(c.instance_id)?.into(),
        created_at_ms: row.at(c.created_at_ms)?,
        started_by: started_by_at(row, c.started_by)?,
        archived_at_ms: row.at(c.archived_at_ms)?,
        setup: json_at(row, c.setup)?.unwrap_or(SetupStatus::Unknown),
        port_base: row.at(c.port_base)?,
        title: row.at::<Option<String>>(c.title)?.map(Title::stored),
        title_source: text_at(row, c.title_source)?,
        // One that no longer reads, from a build whose idea of a link this one doesn't share, is looked for again.
        pull_request_link: json_at(row, c.pull_request_link)?,
        // Written only by this hub, as JSON. One it can't read is as good as none.
        comment_draft: json_at(row, c.comment_draft)?,
        user_active_at_ms: row.at(c.user_active_at_ms)?,
        pull_request_branch: row.at::<Option<String>>(c.pull_request_branch)?.map(BranchName::from),
        rev: rev_of(row, c.rev)?,
    })
}

/// `None` until it has looked. Without how many files were uncommitted, which the hub keeps in the observation
/// `WorkspacePullRequest`.
fn linked_text(linked: Option<&PullRequestLinked>) -> Result<Option<String>, StoreError> {
    let stored = |linked: &PullRequestLinked| {
        let link = linked.link.as_ref().map(|link| StoredLink {
            repository: &link.repository,
            number: link.number,
            url: &link.url,
        });
        serde_json::to_string(&link)
    };
    Ok(linked.map(stored).transpose()?)
}

/// Reads back as [`PullRequestLink`](protocol::model::PullRequestLink).
#[derive(Serialize)]
struct StoredLink<'a> {
    repository: &'a GithubRepositoryName,
    number: IssueNumber,
    url: &'a str,
}

fn with_workspace_values<R>(
    conn: &Connection,
    workspace: &Workspace,
    placement: Option<&super::WorkspacePlacement>,
    client_request_id: Option<&ClientRequestId>,
    write: impl FnOnce(WorkspaceValues<'_>) -> Result<R, StoreError>,
) -> Result<R, StoreError> {
    let repo_source = placement.map(|p| serde_json::to_string(&p.source)).transpose()?.unwrap_or_default();
    let worker_env = placement.map(|p| serde_json::to_string(&p.environment)).transpose()?.unwrap_or_default();
    let repository_id = match &workspace.repository_id {
        Some(id) => id.to_string(),
        None => conn.query_row(
            "SELECT id FROM repositories WHERE project_id = ? AND position = 0",
            [workspace.project_id.as_str()],
            OneValue::read::<String>,
        )?,
    };
    let values = WorkspaceValues {
        id: &workspace.id.as_str(),
        project_id: &workspace.project_id.as_str(),
        repository_id: &repository_id,
        name: &workspace.name,
        branch: &workspace.branch.as_str(),
        base_ref: &workspace.base_ref,
        path: &workspace.path,
        status: &text_of(&workspace.status),
        provider: &workspace.provider.as_str(),
        instance_id: &workspace.instance_id.as_str(),
        created_at_ms: &workspace.created_at_ms,
        archived_at_ms: &workspace.archived_at_ms,
        setup: &serde_json::to_string(&workspace.setup)?,
        port_base: &i64::from(workspace.port_base),
        title: &workspace.title.as_deref(),
        title_source: &text_of(&workspace.title_source),
        pull_request_link: &linked_text(workspace.pull_request_link.as_ref())?,
        user_active_at_ms: &workspace.user_active_at_ms,
        comment_draft: &workspace.comment_draft.as_ref().map(serde_json::to_string).transpose()?,
        pull_request_branch: &workspace.pull_request_branch.as_ref().map(BranchName::as_str),
        started_by: &started_by_column(&workspace.started_by)?,
        client_request_id: &client_request_id.map(ClientRequestId::as_str),
        repo_source: &repo_source,
        worker_environment: &worker_env,
    };
    write(values)
}

impl Store {
    /// `None` if its name is taken in its repository. Its instance is recorded with it, so it's recorded before its
    /// provider is asked for it.
    pub fn insert_workspace(
        &self,
        workspace: &Workspace,
        placement: &super::WorkspacePlacement,
        client_request_id: Option<&ClientRequestId>,
    ) -> Result<Option<Made<Workspace>>, StoreError> {
        let mut conn = lock(&self.writer);
        if let Some(made) = made_by(&conn, client_request_id)? {
            return Ok(Some(Made::Earlier(made)));
        }
        let tx = conn.transaction()?;
        let added = with_workspace_values(&tx, workspace, Some(placement), client_request_id, |values| {
            let insert =
                format!("INSERT INTO workspaces {} ON CONFLICT (project_id, name) DO NOTHING", WorkspaceValues::INSERT);
            Ok(tx.execute(&insert, values.params())?)
        })?;
        if added == 0 {
            return Ok(None);
        }
        let stage =
            if workspace.status == WorkspaceStatus::Creating { InstanceStage::Creating } else { InstanceStage::Ready };
        record_instance(&tx, &workspace.instance_id, &workspace.provider, stage, workspace.created_at_ms)?;
        let made = inserted(&tx, workspace.id.as_str())?;
        tx.commit()?;
        Ok(Some(made))
    }

    /// Replaces the columns of an existing workspace row using [`WorkspaceValues`], letting SQLite triggers assign the
    /// new revision.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_update_workspace(&self, workspace: &Workspace) -> Result<Workspace, StoreError> {
        let conn = lock(&self.writer);
        with_workspace_values(&conn, workspace, None, None, |values| {
            let sql = format!("UPDATE workspaces SET {} WHERE id = ?", WorkspaceValues::UPDATE_SET);
            conn.execute(&sql, values.update_params(&workspace.id.as_str()))?;
            Ok(())
        })?;
        drop(conn);
        self.get_workspace(&workspace.id)
    }

    /// `None` if there was nothing to remove.
    pub fn delete_workspace(&self, id: &WorkspaceId) -> Result<Option<Rev>, StoreError> {
        self.delete("workspaces", id.as_str())
    }

    pub fn workspace_ready(
        &self,
        id: &WorkspaceId,
        path: &str,
        branch: &BranchName,
        base_ref: &str,
    ) -> Result<Workspace, StoreError> {
        lock(&self.writer).execute(
            "UPDATE workspaces SET path = ?, branch = ?, base_ref = ?, status = ? WHERE id = ?",
            params![path, branch.as_str(), base_ref, text_of(&WorkspaceStatus::Ready), id.as_str()],
        )?;
        self.get_workspace(id)
    }

    /// Gives a workspace another name and branch, as when git already has a directory, a branch or a folder of branches
    /// by the one it had. Only before it's ready, since once it has a branch, the branch is in a folder of its name. So
    /// is its worktree, unless the workspace has its own machine.
    /// `None` if another in its repository has the name, or it's no longer being made.
    pub fn rename_unready_workspace(
        &self,
        id: &WorkspaceId,
        name: &str,
        branch: &BranchName,
    ) -> Result<Option<Workspace>, StoreError> {
        let changed = lock(&self.writer).execute(
            "UPDATE OR IGNORE workspaces SET name = ?, branch = ? WHERE id = ? AND status = ?",
            params![name, branch.as_str(), id.as_str(), text_of(&WorkspaceStatus::Creating)],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.get_workspace(id).map(Some)
    }

    /// If it's where that starts from, so only one request can do it at once.
    pub fn start_move(&self, id: &WorkspaceId, moving: Move) -> Result<Option<Workspace>, StoreError> {
        let changed = lock(&self.writer).execute(
            "UPDATE workspaces SET status = ? WHERE id = ? AND status = ?",
            params![text_of(&moving.during()), id.as_str(), text_of(&moving.before())],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.get_workspace(id).map(Some)
    }

    /// When it was archived moves only as archiving is done, and goes only as restoring is.
    pub fn end_move(&self, id: &WorkspaceId, moving: Move, ended: Ended) -> Result<Workspace, StoreError> {
        let conn = lock(&self.writer);
        match ended {
            Ended::Done => {
                let archived_at = (moving == Move::Archive).then(|| self.clock.now_ms());
                conn.execute(
                    "UPDATE workspaces SET status = ?, archived_at_ms = ? WHERE id = ?",
                    params![text_of(&moving.after()), archived_at, id.as_str()],
                )?;
            }
            // Only from where the move left it, so nothing else is undone.
            Ended::PutBack => {
                conn.execute(
                    "UPDATE workspaces SET status = ? WHERE id = ? AND status = ?",
                    params![text_of(&moving.before()), id.as_str(), text_of(&moving.during())],
                )?;
            }
        }
        workspace_on(&conn, id)
    }

    /// Their records go on saying so until the next hub has settled each.
    pub fn moves_left(&self) -> Result<Vec<(WorkspaceId, Move)>, StoreError> {
        let conn = lock(&self.reader);
        let mut left = Vec::new();
        for moving in [Move::Archive, Move::Restore] {
            let mut statement =
                conn.prepare_cached("SELECT id FROM workspaces WHERE status = ? ORDER BY created_at_ms")?;
            let ids = statement.query_map([text_of(&moving.during())], OneValue::read::<String>)?;
            for id in ids {
                left.push((WorkspaceId::from(id?), moving));
            }
        }
        Ok(left)
    }

    /// Records the pull request found, or with `None`, that it's no longer known. Returns the workspace only when that
    /// changed it, so finding the same again moves no revision.
    pub fn set_workspace_pull_request(
        &self,
        id: &WorkspaceId,
        linked: Option<&PullRequestLinked>,
        branch: Option<&BranchName>,
    ) -> Result<Option<Workspace>, StoreError> {
        let linked = linked_text(linked)?;
        let changed = lock(&self.writer).execute(
            "UPDATE workspaces SET pull_request_link = ?1, pull_request_branch = ?2
                 WHERE id = ?3 AND (pull_request_link IS NOT ?1 OR pull_request_branch IS NOT ?2)",
            params![linked, branch.map(BranchName::as_str), id.as_str()],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.get_workspace(id).map(Some)
    }

    /// Sets the workspace's setup and returns its record, which is as it was if its setup had got there already.
    pub fn set_workspace_setup(&self, id: &WorkspaceId, setup: SetupStatus) -> Result<Workspace, StoreError> {
        lock(&self.writer).execute(
            "UPDATE workspaces SET setup = ?1 WHERE id = ?2 AND setup IS NOT ?1",
            params![serde_json::to_string(&setup)?, id.as_str()],
        )?;
        self.get_workspace(id)
    }

    /// The start of ten ports nothing else has. Never reused, so a restored workspace keeps its ports.
    pub fn next_port_base(&self) -> Result<u16, StoreError> {
        let highest: u16 =
            lock(&self.reader).query_row("SELECT COALESCE(MAX(port_base), 0) FROM workspaces", [], OneValue::read)?;
        let next = if highest == 0 { FIRST_PORT_BASE } else { highest + PORTS_PER_WORKSPACE };
        // Past the top of the range, start again rather than fail. A clash is possible, but only
        // after thousands of workspaces, and it only matters if both are running a server.
        Ok(if next + PORTS_PER_WORKSPACE > 65_000 { FIRST_PORT_BASE } else { next })
    }

    /// A setup that was running when the hub stopped never finished, and its worker has gone.
    pub fn fail_interrupted_setups(&self) -> Result<(), StoreError> {
        let running = serde_json::to_string(&SetupStatus::Running)?;
        let failed = serde_json::to_string(&SetupStatus::Failed { code: None })?;
        lock(&self.writer).execute("UPDATE workspaces SET setup = ? WHERE setup = ?", params![failed, running])?;
        Ok(())
    }

    /// Returns whether it was on another.
    pub fn set_workspace_branch(&self, id: &WorkspaceId, branch: &BranchName) -> Result<bool, StoreError> {
        let update = "UPDATE workspaces SET branch = ?1 WHERE id = ?2 AND branch IS NOT ?1";
        Ok(lock(&self.writer).execute(update, params![branch.as_str(), id.as_str()])? > 0)
    }

    pub fn get_workspace(&self, id: &WorkspaceId) -> Result<Workspace, StoreError> {
        workspace_on(&lock(&self.reader), id)
    }

    /// The workspaces, in the order [`Workspace::oldest_first`] gives them.
    pub fn list_workspaces(&self, include_archived: bool) -> Result<Vec<Workspace>, StoreError> {
        let conn = lock(&self.reader);
        let filter = if include_archived { "" } else { "WHERE status != 'archived'" };
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM workspaces {filter} ORDER BY created_at_ms, id",
            WorkspaceColumns::LIST
        ))?;
        let rows = statement.query_map([], workspace_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn names_in_project(&self, project_id: &ProjectId) -> Result<Vec<String>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached("SELECT name FROM workspaces WHERE project_id = ?")?;
        let rows = statement.query_map([project_id.as_str()], OneValue::read)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    /// Its instance is marked to be destroyed, however far it got, since nothing else names it once the workspace goes.
    pub fn take_unfinished_workspaces(&self) -> Result<Vec<Workspace>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let creating = text_of(&WorkspaceStatus::Creating);
        let workspaces = {
            let mut statement =
                tx.prepare_cached(&format!("SELECT {} FROM workspaces WHERE status = ?", WorkspaceColumns::LIST))?;
            let rows = statement.query_map([&creating], workspace_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.execute(
            "UPDATE instances SET stage = ?1 WHERE id IN (SELECT instance_id FROM workspaces WHERE status = ?2)",
            params![text_of(&InstanceStage::Destroying), creating],
        )?;
        tx.execute("DELETE FROM workspaces WHERE status = ?", [&creating])?;
        tx.commit()?;
        Ok(workspaces)
    }
}
