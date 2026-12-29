use protocol::client::switches::Switches;
use protocol::client::updates::Channel;
use protocol::model::{AccountDefault, GithubAccountId, GithubSettings, HubId, HubSettings, SentCredential};
use rusqlite::Connection;

use super::super::{ByColumn, Columns, OneValue, Scan, Store, StoreError, columns, json_at, lock, rev_of, text_at};

columns! {
    struct SettingsColumns {
        keep_awake, allow_asked_in_full_access, browser_on, computer_on, codex_apps_on, auto_update, update_channel, rev,
        github_account_id, github_sent, github_left_to_machine, github_set_up, clones, local_project_github,
        public_address_on, keep_titles_up_to_date, local_project_aws,
        usage_credit_models,
    }
}

columns! {
    struct DefaultColumns { agent, account_id, automatic }
}

/// The hub reads both in one snapshot. Client 6 receives only the settings record.
#[derive(Debug, PartialEq, Eq)]
pub struct Preferences {
    pub settings: HubSettings,
    pub channel: Channel,
    /// Each as it's stored, even one this hub can't offer.
    pub switches: Switches,
}

pub(in super::super) fn hub_settings(conn: &Connection) -> rusqlite::Result<HubSettings> {
    Ok(preferences(conn)?.settings)
}

pub(in super::super) fn allows_asked_in_full_access_on(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT allow_asked_in_full_access FROM hub_settings", [], OneValue::read)
}

pub(super) fn preferences(conn: &Connection) -> rusqlite::Result<Preferences> {
    let c = SettingsColumns::at(0);
    conn.query_row(&format!("SELECT {} FROM hub_settings", SettingsColumns::LIST), [], |row| {
        // The outer SELECT remains active while the defaults are read, keeping one SQLite snapshot.
        let d = DefaultColumns::at(0);
        let mut defaults =
            conn.prepare_cached(&format!("SELECT {} FROM account_defaults ORDER BY agent", DefaultColumns::LIST))?;
        let account_defaults = defaults
            .query_map([], |row| {
                Ok(AccountDefault {
                    agent: text_at(row, d.agent)?,
                    account: row.at::<String>(d.account_id)?.into(),
                    automatic: row.at(d.automatic)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let settings = HubSettings {
            clones: Some(json_at(row, c.clones)?.unwrap_or_default()),
            account_defaults: Some(account_defaults),
            keep_awake: row.at(c.keep_awake)?,
            allow_asked_in_full_access: Some(row.at(c.allow_asked_in_full_access)?),
            browser_on: Some(row.at(c.browser_on)?),
            computer_on: Some(row.at(c.computer_on)?),
            codex_apps_on: Some(row.at(c.codex_apps_on)?),
            project_tool_servers: true,
            auto_update: Some(row.at(c.auto_update)?),
            local_project_github: Some(row.at(c.local_project_github)?),
            github: Some(GithubSettings {
                account: row.at::<Option<String>>(c.github_account_id)?.map(GithubAccountId::from),
                sent: json_at(row, c.github_sent)?,
                left_to_machine: json_at(row, c.github_left_to_machine)?.unwrap_or_default(),
                set_up: json_at(row, c.github_set_up)?.unwrap_or_default(),
            }),
            rev: rev_of(row, c.rev)?,
        };
        let switches = Switches {
            usage_credit_models: Some(row.at(c.usage_credit_models)?),
            public_address_on: Some(row.at(c.public_address_on)?),
            keep_titles_up_to_date: Some(row.at(c.keep_titles_up_to_date)?),
            local_project_aws: Some(row.at(c.local_project_aws)?),
            ..Switches::from(&settings)
        };
        Ok(Preferences { settings, channel: text_at(row, c.update_channel)?, switches })
    })
}

pub(in super::super) fn usage_credit_models(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT usage_credit_models FROM hub_settings", [], OneValue::read)
}

impl Store {
    /// Called with the GitHub logins' lock held, after checking the account and its login. Only a default that ends up
    /// different moves the revision.
    #[cfg(test)]
    pub(crate) fn set_github_default(&self, account: Option<&GithubAccountId>) -> Result<HubSettings, StoreError> {
        self.choose_github_default(account, &[])
    }

    pub(crate) fn choose_github_default(
        &self,
        account: Option<&GithubAccountId>,
        apply_to: &[protocol::model::WorkspaceId],
    ) -> Result<HubSettings, StoreError> {
        self.transaction(|tx| {
            tx.execute(
                "UPDATE hub_settings SET github_account_id = ?1 WHERE github_account_id IS NOT ?1",
                [account.map(GithubAccountId::as_str)],
            )?;
            super::super::worker_logins::apply_account(tx, None, account, apply_to)?;
            Ok(hub_settings(tx)?)
        })
    }

    /// Returns the settings when that changed them, so a renewal that changes only the token changes nothing. Called
    /// with the GitHub logins' lock held.
    pub(crate) fn record_github_sent(&self, sent: &SentCredential) -> Result<Option<HubSettings>, StoreError> {
        let sent = serde_json::to_string(sent)?;
        let conn = lock(&self.writer);
        let changed = conn.execute("UPDATE hub_settings SET github_sent = ?1 WHERE github_sent IS NOT ?1", [&sent])?;
        Ok(if changed == 0 { None } else { Some(hub_settings(&conn)?) })
    }

    /// This hub's ID, made when its database was.
    pub fn hub_id(&self) -> Result<HubId, StoreError> {
        let id: String = lock(&self.reader).query_row("SELECT hub_id FROM hub_identity", [], OneValue::read)?;
        Ok(id.as_str().into())
    }

    pub fn preferences(&self) -> Result<Preferences, StoreError> {
        Ok(preferences(&lock(&self.reader))?)
    }

    pub fn hub_settings(&self) -> Result<HubSettings, StoreError> {
        Ok(hub_settings(&lock(&self.reader))?)
    }

    pub(crate) fn preferences_for(&self, scan: &Scan) -> Result<Preferences, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        Ok(preferences(&reader)?)
    }

    pub(crate) fn usage_credit_models(&self) -> Result<bool, StoreError> {
        Ok(usage_credit_models(&lock(&self.reader))?)
    }
}
