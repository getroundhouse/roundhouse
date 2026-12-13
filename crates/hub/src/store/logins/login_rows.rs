use protocol::model::{Account, AccountId, AgentKind, AgentSignIn, HeldLogin, HubSettings};
use rusqlite::{OptionalExtension as _, Row, params};
use tool_sign_in::chatgpt::Registration;

use super::super::accounts::account_or_missing;
use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, maybe_text_at, text_of};
use crate::login_files::LoginFile;

/// Who chose an account's ID, which says whether a login connected to it can be the account's login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdFrom {
    /// Its agents' adapter, from the login on a worker's machine.
    Adapter,
    /// The hub, for a login it was given for agents of this kind.
    Hub(AgentKind),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LoginRow {
    pub(crate) id_from: IdFrom,
    pub(crate) file: Option<LoginFile>,
}

pub(crate) struct Held {
    pub(crate) account: AccountId,
    pub(crate) file: LoginFile,
    pub(crate) login: HeldLogin,
    pub(crate) sign_in: Option<AgentSignIn>,
}

pub(crate) struct Connected {
    pub(crate) account: Account,
    pub(crate) replaced: Option<LoginFile>,
    pub(crate) defaults: Option<HubSettings>,
}

#[derive(Clone, Copy)]
pub(crate) struct Connecting<'a> {
    pub(crate) account: &'a AccountId,
    pub(crate) agent: AgentKind,
    pub(crate) name: &'a str,
    pub(crate) file: &'a LoginFile,
    pub(crate) connected_at_ms: i64,
    pub(crate) ends_at_ms: Option<i64>,
    pub(crate) registration: Option<&'a Registration>,
}

columns! {
    #[expect(clippy::struct_field_names, reason = "each is a column's name, as the table spells it")]
    pub(in super::super) struct LoginColumns { login_agent, login_file, login_connected_at_ms, login_ends_at_ms }
}

columns! {
    struct OwnerColumns { id }
}

columns! {
    struct RegistrationColumns { id, chatgpt_registration }
}

/// It holds one only when the file is one the hub names and it says when it was connected. One that names another file
/// is cleared as the hub starts.
pub(in super::super) fn login_at(
    row: &Row<'_>,
    c: LoginColumns,
) -> rusqlite::Result<(IdFrom, Option<(LoginFile, HeldLogin)>)> {
    let id_from = match maybe_text_at(row, c.login_agent)? {
        Some(agent) => IdFrom::Hub(agent),
        None => IdFrom::Adapter,
    };
    let file = row.at::<Option<String>>(c.login_file)?.as_deref().and_then(LoginFile::parse);
    let connected_at_ms: Option<i64> = row.at(c.login_connected_at_ms)?;
    let ends_at_ms: Option<i64> = row.at(c.login_ends_at_ms)?;
    let held =
        file.zip(connected_at_ms).map(|(file, connected_at_ms)| (file, HeldLogin { connected_at_ms, ends_at_ms }));
    Ok((id_from, held))
}

fn owned_login_columns() -> String {
    format!("{}, {}", OwnerColumns::LIST, LoginColumns::LIST)
}

fn owned_login_at(row: &Row<'_>) -> rusqlite::Result<(AccountId, Option<(LoginFile, HeldLogin)>)> {
    let id = row.at::<String>(OwnerColumns::at(0).id)?.into();
    let (_, held) = login_at(row, LoginColumns::at(OwnerColumns::COUNT))?;
    Ok((id, held))
}

impl Store {
    pub(crate) fn registrations(&self, agent: AgentKind) -> Result<Vec<(AccountId, Registration)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM accounts WHERE login_agent = ? AND chatgpt_registration IS NOT NULL",
            RegistrationColumns::LIST,
        ))?;
        let c = RegistrationColumns::at(0);
        let rows = statement.query_map([text_of(&agent)], |row| {
            Ok((row.at::<String>(c.id)?.into(), row.at::<String>(c.chatgpt_registration)?))
        })?;
        rows.map(|row| {
            let (id, json) = row?;
            Ok((id, serde_json::from_str(&json)?))
        })
        .collect()
    }

    /// The one connected most recently first.
    pub(crate) fn held_logins(&self, agent: AgentKind) -> Result<Vec<Held>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, {} FROM accounts WHERE login_agent = ? AND login_file IS NOT NULL
                 ORDER BY login_connected_at_ms DESC, id",
            RegistrationColumns::LIST,
            LoginColumns::LIST
        ))?;
        let c = RegistrationColumns::at(0);
        let rows = statement.query_map([text_of(&agent)], |row| {
            let account = row.at::<String>(c.id)?.into();
            let registered = !matches!(row.borrowed_at(c.chatgpt_registration)?, rusqlite::types::ValueRef::Null);
            let sign_in = registered.then_some(AgentSignIn::ChatGpt);
            let (_, held) = login_at(row, LoginColumns::at(RegistrationColumns::COUNT))?;
            Ok(held.map(|(file, login)| Held { account, file, login, sign_in }))
        })?;
        let mut held = Vec::new();
        for row in rows {
            held.extend(row?);
        }
        Ok(held)
    }

    pub(crate) fn login_row(&self, id: &AccountId) -> Result<LoginRow, StoreError> {
        let conn = lock(&self.reader);
        let row = conn
            .query_row(&format!("SELECT {} FROM accounts WHERE id = ?", LoginColumns::LIST), [id.as_str()], |row| {
                login_at(row, LoginColumns::at(0))
            })
            .optional()?;
        let (id_from, held) = row.ok_or_else(|| no_account(id))?;
        Ok(LoginRow { id_from, file: held.map(|(file, _)| file) })
    }

    /// Makes the account's record if it has none, and returns the file of the login it replaced, for the hub to let go
    /// of. On disk before this returns, so a login the hub has said it holds isn't lost to a power cut, and the hub
    /// lets go of the replaced login's file only after.
    pub(crate) fn connect_login(&self, connecting: &Connecting<'_>) -> Result<Connected, StoreError> {
        let Connecting { account: id, agent, name, file, connected_at_ms, ends_at_ms, registration } = *connecting;
        let registration = registration.map(serde_json::to_string).transpose()?;
        self.lasting(|tx| {
            let replaced: Option<String> = tx
                .query_row("SELECT login_file FROM accounts WHERE id = ?", [id.as_str()], OneValue::read)
                .optional()?
                .flatten();
            tx.execute(
                "INSERT INTO accounts (id, name, login_agent, login_file, login_connected_at_ms, login_ends_at_ms, chatgpt_registration)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT (id) DO UPDATE
                     SET name = excluded.name, login_agent = excluded.login_agent, login_file = excluded.login_file,
                         login_connected_at_ms = excluded.login_connected_at_ms,
                         login_ends_at_ms = excluded.login_ends_at_ms,
                         chatgpt_registration = excluded.chatgpt_registration",
                params![id.as_str(), name, text_of(&agent), file.as_str(), connected_at_ms, ends_at_ms, registration],
            )?;
            let record = account_or_missing(tx, id)?;
            let first = tx.execute(
                "INSERT INTO account_defaults (agent, account_id) VALUES (?, ?)
                ON CONFLICT (agent) DO NOTHING",
                params![text_of(&agent), id.as_str()],
            )?;
            let defaults =
                if first > 0 { Some(super::super::hub_settings::hub_settings(tx, self.browser)?) } else { None };
            Ok(Connected { account: record, replaced: replaced.as_deref().and_then(LoginFile::parse), defaults })
        })
    }

    /// Returns its record when that changed it.
    pub(crate) fn rename_account(&self, id: &AccountId, name: &str) -> Result<Option<Account>, StoreError> {
        let conn = lock(&self.writer);
        let changed =
            conn.execute("UPDATE accounts SET name = ?1 WHERE id = ?2 AND name IS NOT ?1", params![name, id.as_str()])?;
        Ok(if changed > 0 { Some(account_or_missing(&conn, id)?) } else { None })
    }

    /// Keeping the rest of its record, and returns the record when that changed it. The hub lets go of the login's file
    /// first, so a power cut that takes this back leaves a row naming a file that's gone, which is cleared as the hub
    /// next starts.
    pub(crate) fn clear_login(&self, id: &AccountId) -> Result<Option<Account>, StoreError> {
        let conn = lock(&self.writer);
        let changed = conn.execute(
            "UPDATE accounts SET login_file = NULL, login_connected_at_ms = NULL, login_ends_at_ms = NULL
                 WHERE id = ? AND login_file IS NOT NULL",
            [id.as_str()],
        )?;
        Ok(if changed > 0 { Some(account_or_missing(&conn, id)?) } else { None })
    }

    /// The login file each account names, for the hub to make the files and the rows agree as it starts. `None` for a
    /// row that names one but doesn't hold it, which tidying clears.
    pub(crate) fn login_files(&self) -> Result<Vec<(AccountId, Option<LoginFile>)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn
            .prepare_cached(&format!("SELECT {} FROM accounts WHERE login_file IS NOT NULL", owned_login_columns()))?;
        let rows =
            statement.query_map([], |row| owned_login_at(row).map(|(id, held)| (id, held.map(|(file, _)| file))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn no_account(id: &AccountId) -> StoreError {
    StoreError::NotFound { kind: "account", id: id.to_string() }
}
