use protocol::client::related_records::{Change, Reading, Snapshot, Start};
use protocol::model::{Account, AgentKind, ChatId, OpenQuestion, ProviderName, Records, Rev, WorkspaceId};
use protocol::model_scale::ModelPreferences;
use rusqlite::{Row, Transaction};

use super::accounts::accounts;
use super::github_accounts::github_accounts;
use super::github_apps::github_apps;
use super::github_sign_ins::github_sign_ins;
use super::hub_settings::hub_settings;
use super::machine_info::AmbientLogins;
use super::new_workspace_draft::new_workspace_draft;
use super::proposals::proposals_of;
use super::replies_heard::replies_heard_of;
use super::repos::{ProjectColumns, RepositoryColumns, project_from_row, repository_from_row};
use super::subagents::subagents_of;
use super::tool_servers::tool_servers;
use super::{Columns, Scan, Store, StoreError, current_rev, lock};

pub(crate) struct CatalogSnapshot {
    pub(crate) through: Rev,
    pub(crate) accounts: Vec<Account>,
    pub(crate) preferences: ModelPreferences,
    pub(crate) ambient_logins: AmbientLogins,
    pub(crate) usage_credit_models: bool,
}

/// What a chat's records list needs to catch up from an earlier revision.
pub(crate) struct RelatedSince {
    pub(crate) rev: Rev,
    /// Subagents, proposals and replies heard changed since. They last as long as the chat, so none is ever missing.
    pub(crate) changed: Vec<Change>,
    /// All there are, as are those below.
    pub(crate) open_questions: Vec<OpenQuestion>,
    /// The hub keeps these, and adds them.
    pub(crate) observations: Vec<Reading>,
    pub(crate) starts: Vec<Start>,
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

    /// Distinct `(agent, provider)` pairs with an open chat pinned to the ambient login.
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

    /// Lists the hub-level records in one transaction.
    pub fn list_records(&self) -> Result<Records, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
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
            hub_settings: Some(hub_settings(&tx)?),
            accounts: accounts(&tx, None)?,
            new_workspace_draft: Some(new_workspace_draft(&tx)?),
            github_accounts: github_accounts(&tx)?,
            github_sign_ins: github_sign_ins(&tx)?,
            github_apps: github_apps(&tx)?,
            tool_servers: tool_servers(&tx)?,
            // The hub adds the records it keeps in memory.
            providers: Vec::new(),
            model_lists: Vec::new(),
            // Kept apart from the database, as `docs/principles/what-the-hub-keeps.md` says.
            observations: Vec::new(),
            rev: current_rev(&tx)?,
        };
        tx.commit()?;
        Ok(records)
    }

    #[cfg(test)]
    pub(crate) fn list_related_records(&self, chat_id: &ChatId) -> Result<Snapshot, StoreError> {
        self.related_in_workspace(chat_id).map(|(_, records)| records)
    }

    /// The hub keys chat observations by both IDs. Read them with the records in one transaction.
    pub(crate) fn related_in_workspace(&self, chat_id: &ChatId) -> Result<(WorkspaceId, Snapshot), StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let workspace = super::chats::workspace_of(&tx, chat_id)?;
        let records = Snapshot {
            chat_id: chat_id.clone(),
            starts: super::started_by::starts_by(&tx, chat_id)?,
            subagents: subagents_of(&tx, chat_id, None)?,
            proposals: proposals_of(&tx, chat_id, None)?,
            open_questions: super::questions::open_questions(&tx, chat_id)?,
            replies_heard: replies_heard_of(&tx, chat_id, None)?,
            // Observations, which the hub keeps, and lists with these.
            observations: Vec::new(),
            rev: current_rev(&tx)?,
        };
        tx.commit()?;
        Ok((workspace, records))
    }

    /// As [`Self::related_in_workspace`], without reading the history that hasn't changed.
    pub(crate) fn related_since(
        &self,
        chat_id: &ChatId,
        after: Rev,
    ) -> Result<(WorkspaceId, RelatedSince), StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let workspace = super::chats::workspace_of(&tx, chat_id)?;
        let subagents = subagents_of(&tx, chat_id, Some(after))?.into_iter().map(Change::Subagent);
        let proposals = proposals_of(&tx, chat_id, Some(after))?.into_iter().map(|v| Change::Proposal(Box::new(v)));
        let heard = replies_heard_of(&tx, chat_id, Some(after))?.into_iter().map(Change::ReplyHeard);
        let since = RelatedSince {
            rev: current_rev(&tx)?,
            changed: subagents.chain(proposals).chain(heard).collect(),
            open_questions: super::questions::open_questions(&tx, chat_id)?,
            observations: Vec::new(),
            starts: super::started_by::starts_by(&tx, chat_id)?,
        };
        tx.commit()?;
        Ok((workspace, since))
    }
}

fn rows<T>(
    tx: &Transaction<'_>,
    sql: &str,
    from_row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    tx.prepare(sql)?.query_map([], from_row)?.collect()
}
