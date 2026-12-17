use protocol::client::listed::SessionRecords;
use protocol::client::records::Projects;
use protocol::model::{Account, Records, Rev, SessionId};
use rusqlite::{Row, Transaction};

use super::accounts::accounts;
use super::comments::{CommentColumns, comment_from_row};
use super::github_accounts::github_accounts;
use super::github_apps::github_apps;
use super::github_sign_ins::github_sign_ins;
use super::hub_settings::hub_settings;
use super::new_workspace_draft::new_workspace_draft;
use super::proposals::proposals_of;
use super::replies_heard::replies_heard_of;
use super::repos::{ProjectColumns, RepositoryColumns, project_from_row, repository_from_row};
use super::sessions::{SessionColumns, session_from_row};
use super::subagents::subagents_of;
use super::tool_servers::tool_servers;
use super::workspaces::{WorkspaceColumns, workspace_from_row};
use super::{Columns, Scan, Store, StoreError, current_rev, lock};

fn project_records(tx: &Transaction<'_>) -> rusqlite::Result<Projects> {
    Ok(Projects {
        projects: rows(
            tx,
            &format!("SELECT {} FROM projects ORDER BY name, id", ProjectColumns::LIST),
            project_from_row,
        )?,
        repositories: rows(
            tx,
            &format!("SELECT {} FROM repositories ORDER BY project_id, position", RepositoryColumns::LIST),
            repository_from_row,
        )?,
    })
}

impl Store {
    pub(crate) fn catalog_accounts(&self, scan: &Scan) -> Result<(Rev, Vec<Account>), StoreError> {
        let mut conn = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = conn.transaction()?;
        let listed = (current_rev(&tx)?, accounts(&tx, Some(scan))?);
        tx.commit()?;
        Ok(listed)
    }

    /// A project added between two reads must appear with its repositories or not at all.
    pub(crate) fn list_project_records(&self) -> Result<Projects, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let mut listed = project_records(&tx)?;
        listed.projects.retain(|p| p.archived_at_ms.is_none());
        let active = listed.projects.iter().map(|p| &p.id).collect::<std::collections::HashSet<_>>();
        listed.repositories.retain(|r| !r.detached && active.contains(&r.project_id));
        tx.commit()?;
        Ok(listed)
    }

    /// Lists every record in one transaction, so it's everything as of one revision. Each kind is in the order
    /// `protocol` lists them in.
    pub fn list_records(&self) -> Result<Records, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let sessions =
            rows(&tx, &format!("SELECT {} FROM sessions ORDER BY created_at_ms, id", SessionColumns::LIST), |row| {
                session_from_row(row).map(|stored| stored.session)
            })?;
        let Projects { projects, repositories } = project_records(&tx)?;
        let records = Records {
            projects,
            repositories,
            workspaces: rows(
                &tx,
                &format!("SELECT {} FROM workspaces ORDER BY created_at_ms, id", WorkspaceColumns::LIST),
                workspace_from_row,
            )?,
            sessions,
            comments: rows(
                &tx,
                &format!("SELECT {} FROM diff_comments ORDER BY created_at_ms, id", CommentColumns::LIST),
                comment_from_row,
            )?,
            hub_settings: Some(hub_settings(&tx)?),
            accounts: accounts(&tx, None)?,
            new_workspace_draft: Some(new_workspace_draft(&tx)?),
            github_accounts: github_accounts(&tx)?,
            github_sign_ins: github_sign_ins(&tx)?,
            github_apps: github_apps(&tx)?,
            tool_servers: tool_servers(&tx)?,
            // The hub adds the records it keeps in memory.
            providers: Vec::new(),
            terminals: Vec::new(),
            model_lists: Vec::new(),
            hub_update: None,
            // Kept apart from the database, as `docs/principles/keeping-observations.md` says.
            observations: Vec::new(),
            rev: current_rev(&tx)?,
        };
        tx.commit()?;
        Ok(records)
    }

    /// Lists the session's records in one transaction, so they're all as of one revision.
    pub fn list_session_records(&self, session_id: &SessionId) -> Result<SessionRecords, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let records = SessionRecords {
            session_id: session_id.clone(),
            subagents: subagents_of(&tx, session_id)?,
            proposals: proposals_of(&tx, session_id)?,
            open_questions: super::questions::open_questions(&tx, session_id)?,
            replies_heard: replies_heard_of(&tx, session_id)?,
            // Observations, which the hub keeps, and lists with these.
            observations: Vec::new(),
            rev: current_rev(&tx)?,
        };
        tx.commit()?;
        Ok(records)
    }
}

fn rows<T>(
    tx: &Transaction<'_>,
    sql: &str,
    from_row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    tx.prepare(sql)?.query_map([], from_row)?.collect()
}
