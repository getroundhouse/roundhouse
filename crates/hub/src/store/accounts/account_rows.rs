use protocol::model::{Account, AccountId, AgentAccount, AgentKind, ChatId, ProviderName, Reserve};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::chats::{on_the_hubs, workspace_of};
use super::super::logins::{IdFrom, LoginColumns, login_at};
use super::super::{ByColumn, Columns, Fact, OneValue, Scan, Store, StoreError, columns, lock, rev_of};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Launched {
    /// When it's new, or when naming it brought when it was last used up to the chat's last send.
    pub account: Option<Account>,
    /// It names another account than it did, or it's on the ambient login now.
    pub chat: bool,
    /// The chat was on none, and its worker said whose login its agent runs under.
    pub ambient: bool,
    /// `(agent, provider)` written to `machine_agent_logins` for an ambient launch.
    pub ambient_reported: Option<(AgentKind, ProviderName)>,
}

/// Oldest first.
pub(in super::super) fn accounts(conn: &Connection, scan: Option<&Scan>) -> Result<Vec<Account>, StoreError> {
    let mut statement = conn.prepare_cached("SELECT id FROM accounts ORDER BY rowid")?;
    let mut found = Vec::new();
    // Each account costs another query on the shared reader, even after the caller leaves.
    for id in statement.query_map([], OneValue::read::<String>)? {
        if scan.is_some_and(|scan| !scan.active()) {
            return Err(StoreError::ListExpired);
        }
        if let Some(row) = account(conn, &AccountId::from(id?))? {
            found.push(row);
        }
    }
    Ok(found)
}

columns! {
    struct AccountColumns { id, rev, name, used_at_ms, reserve_percent }
}

/// The account `id`, with none of who it is or what's left of its limits, which are observations.
pub(in super::super) fn account(conn: &Connection, id: &AccountId) -> rusqlite::Result<Option<Account>> {
    conn.query_row(
        &format!(
            "SELECT {}, {}
                     FROM accounts
                     WHERE id = ?",
            AccountColumns::LIST,
            LoginColumns::LIST
        ),
        [id.as_str()],
        |row| {
            let c = AccountColumns::at(0);
            let (id_from, held) = login_at(row, LoginColumns::at(AccountColumns::COUNT))?;
            Ok(Account {
                id: row.at::<String>(c.id)?.into(),
                name: row.at(c.name)?,
                login_agent: match id_from {
                    IdFrom::Hub(agent) => Some(agent),
                    IdFrom::Adapter => None,
                },
                held_login: held.map(|(_, held)| held),
                used_at_ms: row.at(c.used_at_ms)?,
                // Only a reserve the hub took is kept, so one it can't read is as good as none.
                reserve: row
                    .at::<Option<i64>>(c.reserve_percent)?
                    .and_then(|percent| u8::try_from(percent).ok())
                    .and_then(Reserve::new),
                rev: rev_of(row, c.rev)?,
            })
        },
    )
    .optional()
}

impl Store {
    /// Makes the account's record, unless it has one already, as for one nobody has launched under since the database
    /// was made. Returns the record it made.
    pub fn account_made(&self, id: &AccountId) -> Result<Option<Account>, StoreError> {
        let conn = lock(&self.writer);
        let made = conn.execute("INSERT INTO accounts (id) VALUES (?) ON CONFLICT DO NOTHING", [id.as_str()])? > 0;
        Ok(if made { account(&conn, id)? } else { None })
    }

    /// A login that can't be told from another, or nobody logged in, leaves the chat naming none. A chat on the
    /// hub's login goes on naming its account whatever an agent under another login says, as `on_the_hubs` says.
    ///
    /// A chat on none is put on the ambient login once the worker says whose it is. One whose login nobody can say
    /// stays on none, so a launch once a login is added puts it on the default.
    pub(crate) fn reported_login(&self, chat: &ChatId, under: &AgentAccount, at: i64) -> Result<Launched, StoreError> {
        let (launched, workspace) = self.transaction(|tx| {
            let ambient_reported = super::super::machine_info::remember_login(tx, chat, under, at)?;
            let mut launched = launched_under(tx, chat, under)?;
            launched.ambient_reported = ambient_reported;
            Ok((launched, workspace_of(tx, chat)?))
        })?;
        if launched.chat {
            self.chat_changed(chat, &workspace, &[Fact::Settings]);
        }
        Ok(launched)
    }

    #[cfg(test)]
    pub fn launched_under(&self, chat: &ChatId, under: &AgentAccount) -> Result<Launched, StoreError> {
        self.transaction(|tx| Ok(launched_under(tx, chat, under)?))
    }

    pub fn account(&self, id: &AccountId) -> Result<Option<Account>, StoreError> {
        Ok(account(&lock(&self.reader), id)?)
    }
}

fn launched_under(tx: &Connection, chat: &ChatId, under: &AgentAccount) -> rusqlite::Result<Launched> {
    let id = under.logged_in_as();
    let made = match id {
        Some(id) => tx.execute("INSERT INTO accounts (id) VALUES (?) ON CONFLICT (id) DO NOTHING", [id.as_str()])? > 0,
        None => false,
    };
    let on_the_hubs = on_the_hubs(tx, chat)?;
    let named = if on_the_hubs { None } else { Some(name_account(tx, chat, id)?) };
    let (named_another, named) = named.map_or((false, None), |named| (named.chat, named.account));
    let ambient = !on_the_hubs
        && id.is_some()
        && tx.execute(
            "UPDATE chat_execution SET account_source = 'ambient' WHERE chat_id = ? AND account_source IS NULL",
            [chat.as_str()],
        )? > 0;
    let account = match (named, id) {
        (Some(record), _) => Some(record),
        (None, Some(id)) if made => Some(account_or_missing(tx, id)?),
        (None, _) => None,
    };
    Ok(Launched { account, chat: named_another || ambient, ambient, ambient_reported: None })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Named {
    /// The chat's record names another account than it did, or none.
    pub(crate) chat: bool,
    /// The record of the account it names now, when naming it brought when the account was last used up to the
    /// chat's last send, as [`used_by_chat`] says.
    pub(crate) account: Option<Account>,
}

/// A chat that named no account comes to name one at its first launch, and what was sent before then counts for
/// that account. One that named one already keeps its sends counted there, so each send counts for one account.
pub(in super::super) fn name_account(
    conn: &Connection,
    chat: &ChatId,
    account: Option<&AccountId>,
) -> rusqlite::Result<Named> {
    let before = named(conn, chat)?;
    let changed = conn.execute(
        "UPDATE chat_execution SET account_id = ?1 WHERE chat_id = ?2 AND account_id IS NOT ?1",
        params![account.map(AccountId::as_str), chat.as_str()],
    )? > 0;
    let account = if changed && before.is_none() && account.is_some() { used_by_chat(conn, chat)? } else { None };
    Ok(Named { chat: changed, account })
}

fn named(conn: &Connection, chat: &ChatId) -> rusqlite::Result<Option<AccountId>> {
    conn.query_row(
        "SELECT account_id FROM chat_execution WHERE chat_id = ?",
        [chat.as_str()],
        OneValue::read::<Option<String>>,
    )
    .optional()
    .map(|account| account.flatten().map(AccountId::from))
}

/// Brings when the chat's account was last used up to the chat's last send, and returns its record if that
/// changed it. An account used later, in another chat, keeps that.
pub(in super::super) fn used_by_chat(conn: &Connection, chat: &ChatId) -> rusqlite::Result<Option<Account>> {
    let changed = conn.execute(
        "UPDATE accounts SET used_at_ms = chats.user_active_at_ms FROM chats
             JOIN chat_execution ON chat_execution.chat_id = chats.id
             WHERE chats.id = ?1 AND accounts.id = chat_execution.account_id
                 AND chats.user_active_at_ms > coalesce(accounts.used_at_ms, -1)",
        [chat.as_str()],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    let id: String =
        conn.query_row("SELECT account_id FROM chat_execution WHERE chat_id = ?", [chat.as_str()], OneValue::read)?;
    account(conn, &id.into())
}

/// The record of an account that was just written in the same transaction, so it's there.
pub(in super::super) fn account_or_missing(conn: &Connection, id: &AccountId) -> rusqlite::Result<Account> {
    account(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}
