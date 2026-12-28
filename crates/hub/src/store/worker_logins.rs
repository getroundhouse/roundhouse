//! A worker keeps its choice across connections. A new worker on the same workspace chooses
//! again. Only IDs survive a hub restart, so renewal and revocation still go through `GithubLogins`.
use std::collections::HashMap;

use protocol::client::github_accounts::{GithubLoginPreview, ProjectGithubSet};
use protocol::model::{GithubAccountId, ProjectId, WorkspaceId};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum WorkerLogin {
    Machine,
    Hub(Option<GithubAccountId>),
}

columns! {struct Assignment {workspace_id,machine,account}}

fn assignment(row: &Row<'_>) -> rusqlite::Result<(WorkspaceId, WorkerLogin)> {
    let c = Assignment::at(0);
    let login = if row.at::<bool>(c.machine)? {
        WorkerLogin::Machine
    } else {
        WorkerLogin::Hub(row.at::<Option<String>>(c.account)?.map(Into::into))
    };
    Ok((row.at::<String>(c.workspace_id)?.into(), login))
}

columns! {struct ProjectAccount {id,github_account}}

impl Store {
    pub(crate) fn project_accounts(&self) -> Result<HashMap<ProjectId, GithubAccountId>, StoreError> {
        let db = lock(&self.reader);
        let mut read =
            db.prepare(&format!("SELECT {} FROM projects WHERE github_account IS NOT NULL", ProjectAccount::LIST))?;
        let c = ProjectAccount::at(0);
        Ok(read
            .query_map([], |row| Ok((row.at::<String>(c.id)?.into(), row.at::<String>(c.github_account)?.into())))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn set_project_github(&self, asked: &ProjectGithubSet) -> Result<bool, StoreError> {
        self.transaction(|tx| {
            let project = asked.project.as_str();
            let account = asked.account.as_ref().map(GithubAccountId::as_str);
            let values = params![account, project, asked.expected.get()];
            if asked.apply_to.is_empty() {
                return Ok(tx
                    .execute("UPDATE projects SET github_account=?1, name=name WHERE id=?2 AND rev=?3", values)?
                    == 1);
            }
            let valid = "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?2 AND rev=?3
                AND COALESCE(github_account, (SELECT github_account_id FROM hub_settings)) IS ?1)";
            if !tx.query_row(valid, values, OneValue::read::<bool>)? {
                return Ok(false);
            }
            apply_account(tx, Some(project), asked.account.as_ref(), &asked.apply_to)?;
            Ok(true)
        })
    }

    pub(crate) fn worker_login(
        &self,
        workspace: &WorkspaceId,
        managed: bool,
        reconnect: bool,
    ) -> Result<WorkerLogin, StoreError> {
        self.transaction(|tx| {
            let id = workspace.as_str();
            if reconnect {
                let query = format!("SELECT {} FROM worker_logins WHERE workspace_id=?", Assignment::LIST);
                if let Some((_, login)) = tx.query_row(&query, [id], assignment).optional()? {
                    return Ok(login);
                }
            }
            let account = if managed {
                let sql = "SELECT COALESCE(p.github_account, (SELECT github_account_id FROM hub_settings))
                           FROM workspaces w JOIN projects p ON p.id=w.project_id WHERE w.id=?";
                tx.query_row(sql, [id], OneValue::read::<Option<String>>)?.map(Into::into)
            } else {
                None
            };
            let save = "INSERT INTO worker_logins(workspace_id,machine,account) VALUES(?,?,?)
                        ON CONFLICT(workspace_id) DO UPDATE SET machine=excluded.machine,account=excluded.account";
            tx.execute(save, params![id, !managed, account.as_ref().map(GithubAccountId::as_str)])?;
            Ok(if managed { WorkerLogin::Hub(account) } else { WorkerLogin::Machine })
        })
    }

    pub(crate) fn worker_logins(&self) -> Result<HashMap<WorkspaceId, WorkerLogin>, StoreError> {
        let db = lock(&self.reader);
        let mut read = db.prepare(&format!("SELECT {} FROM worker_logins", Assignment::LIST))?;
        Ok(read.query_map([], assignment)?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn login_changes(&self, preview: &GithubLoginPreview) -> Result<Vec<WorkspaceId>, StoreError> {
        let db = lock(&self.reader);
        let (project, account) = match preview {
            GithubLoginPreview::Account { account } => (None, Some(account)),
            GithubLoginPreview::Project { project, account } => (Some(project.as_str()), account.as_ref()),
        };
        let mut read = db.prepare(
            "SELECT w.id FROM workspaces w JOIN worker_logins l ON l.workspace_id=w.id
             JOIN projects p ON p.id=w.project_id
             WHERE l.machine=0 AND ((?1 IS NULL AND p.github_account IS NULL) OR p.id=?1)
               AND l.account IS NOT ?2 ORDER BY w.id",
        )?;
        let ids = read.query_map(params![project, account.map(GithubAccountId::as_str)], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(Into::into)).collect::<rusqlite::Result<_>>()?)
    }
}

/// Recheck membership at write time. A change to the hub default only reaches projects following it.
pub(super) fn apply_account(
    db: &Connection,
    project: Option<&str>,
    account: Option<&GithubAccountId>,
    ids: &[WorkspaceId],
) -> rusqlite::Result<()> {
    let mut set = db.prepare(
        "UPDATE worker_logins SET account=?1 WHERE workspace_id=?2 AND machine=0
        AND EXISTS (SELECT 1 FROM workspaces w JOIN projects p ON p.id=w.project_id
                    WHERE w.id=?2 AND ((?3 IS NULL AND p.github_account IS NULL) OR p.id=?3))",
    )?;
    for id in ids {
        set.execute(params![account.map(GithubAccountId::as_str), id.as_str(), project])?;
    }
    Ok(())
}
