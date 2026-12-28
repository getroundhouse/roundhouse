use protocol::client::listed::SessionRecords;
use protocol::model::{Account, AgentKind, ProviderName, Records, Rev, SessionId};
use protocol::model_scale::ModelPreferences;
use rusqlite::{Row, Transaction};

use super::accounts::accounts;
use super::comments::{CommentColumns, comment_from_row};
use super::github_accounts::github_accounts;
use super::github_apps::github_apps;
use super::github_sign_ins::github_sign_ins;
use super::hub_settings::hub_settings;
use super::machine_info::AmbientLogins;
use super::new_workspace_draft::new_workspace_draft;
use super::proposals::proposals_of;
use super::replies_heard::replies_heard_of;
use super::repos::{ProjectColumns, RepositoryColumns, project_from_row, repository_from_row};
use super::sessions::{select_chat, session_from_row};
use super::subagents::subagents_of;
use super::tool_servers::tool_servers;
use super::workspaces::{WorkspaceColumns, workspace_from_row};
use super::{Columns, Scan, Store, StoreError, current_rev, lock};

pub(crate) struct CatalogSnapshot {
    pub(crate) through: Rev,
    pub(crate) accounts: Vec<Account>,
    pub(crate) preferences: ModelPreferences,
    pub(crate) ambient_logins: AmbientLogins,
    pub(crate) usage_credit_models: bool,
}

impl Store {
    pub(crate) fn catalog_snapshot(&self, scan: &Scan) -> Result<CatalogSnapshot, StoreError> {
        let mut conn = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = conn.transaction()?;
        let snapshot = CatalogSnapshot {
            through: current_rev(&tx)?,
            accounts: accounts(&tx, Some(scan))?,
            preferences: super::model_preferences::preferences(&tx)?,
            ambient_logins: super::machine_info::ambient_logins(&tx)?,
            usage_credit_models: super::hub_settings::usage_credit_models(&tx)?,
        };
        tx.commit()?;
        Ok(snapshot)
    }

    /// Distinct `(agent, provider)` pairs with an open session pinned to the ambient login.
    pub(crate) fn open_ambient_agent_providers(&self) -> Result<Vec<(AgentKind, ProviderName)>, StoreError> {
        use super::{ByColumn as _, text_at};
        super::columns! {
            struct Ambient { agent = "x.agent", provider = "w.provider" }
        }
        let c = Ambient::at(0);
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT DISTINCT {} FROM chats s
             JOIN chat_execution x ON x.chat_id = s.id
             JOIN workspaces w ON w.id = s.workspace_id
             WHERE s.closed_at_ms IS NULL AND w.archived_at_ms IS NULL AND x.account_source = 'ambient'",
            Ambient::LIST
        ))?;
        let rows = statement
            .query_map([], |row| Ok((text_at(row, c.agent)?, ProviderName::from(row.at::<String>(c.provider)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Lists every record in one transaction, so it's everything as of one revision. Each kind is in the order
    /// `protocol` lists them in.
    pub fn list_records(&self) -> Result<Records, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let sessions = rows(&tx, &select_chat("ORDER BY created_at_ms, id"), |row| {
            session_from_row(row).map(|stored| stored.session)
        })?;
        let records = Records {
            projects: rows(
                &tx,
                &format!("SELECT {} FROM projects ORDER BY name, id", ProjectColumns::LIST),
                project_from_row,
            )?,
            repositories: rows(
                &tx,
                &format!("SELECT {} FROM repositories ORDER BY project_id, position", RepositoryColumns::LIST),
                repository_from_row,
            )?,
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
