use std::time::Instant;

use protocol::client::accounts::Choice;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Account, AccountId, AgentKind, HubSettings, Reserve};
use rusqlite::{Connection, params};

use super::super::hub_settings::hub_settings;
use super::super::{Store, StoreError, text_of};
use super::account_rows::account;

impl Store {
    pub(crate) fn set_account_default(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> Result<(), ApiError>,
        agent: AgentKind,
        choice: &Choice,
    ) -> Result<Option<HubSettings>, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        authorize()?;
        // The preference survives a disconnect. Launch checks whether the login works.
        if let Choice::Account(id) = choice
            && account_for_choice(&writer, id)?.login_agent != Some(agent)
        {
            let message =
                "the hub didn't choose that account's ID for a login of that kind, so nothing says the token is its";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        let settings = Self::transaction_on(&mut writer, |tx| {
            match choice {
                Choice::Account(id) => tx.execute(
                    "INSERT INTO account_defaults (agent, account_id) VALUES (?1, ?2)
                     ON CONFLICT (agent) DO UPDATE SET account_id = excluded.account_id, automatic = 0
                     WHERE account_id != excluded.account_id OR automatic",
                    params![text_of(&agent), id.as_str()],
                )?,
                Choice::Automatic => tx.execute(
                    "UPDATE account_defaults SET automatic = 1 WHERE agent = ? AND NOT automatic",
                    [text_of(&agent)],
                )?,
            };
            Ok(hub_settings(tx)?)
        })?;
        if !settings.account_defaults.iter().flatten().any(|row| row.agent == agent) {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "add a login for this kind of agent before putting chats on one automatically",
            ));
        }
        Ok(Some(settings))
    }

    pub(crate) fn set_reserve(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> Result<(), ApiError>,
        id: &AccountId,
        reserve: Option<Reserve>,
    ) -> Result<Option<Account>, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        tx.execute(
            "UPDATE accounts SET reserve_percent = ?2 WHERE id = ?1 AND login_agent IS NOT NULL AND reserve_percent IS NOT ?2",
            params![id.as_str(), reserve.map(Reserve::percent)],
        )
        .map_err(StoreError::from)?;
        let record = account_for_choice(&tx, id)?;
        if record.login_agent.is_none() {
            let message = "only an account whose login was added to the hub can reserve part of its week";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        tx.commit().map_err(StoreError::from)?;
        Ok(Some(record))
    }
}

fn account_for_choice(conn: &Connection, id: &AccountId) -> Result<Account, StoreError> {
    account(conn, id)?.ok_or_else(|| StoreError::NotFound { kind: "account", id: id.to_string() })
}
