use protocol::model::{Account, AccountId, AgentAccount, AgentKind, ProviderName, Reserve, SessionId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::logins::{IdFrom, LoginColumns, login_at};
use super::super::sessions::on_the_hubs;
use super::super::{ByColumn, Columns, OneValue, Scan, Store, StoreError, columns, lock, rev_of};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Launched {
    /// When it's new, or when naming it brought when it was last used up to the session's last send.
    pub account: Option<Account>,
    /// It names another account than it did, or it's on the ambient login now.
    pub session: bool,
    /// The session was on none, and its worker said whose login its agent runs under.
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

    /// A login that can't be told from another, or nobody logged in, leaves the session naming none. A session on the
    /// hub's login goes on naming its account whatever an agent under another login says, as `on_the_hubs` says.
    ///
    /// A session on none is put on the ambient login once the worker says whose it is. One whose login nobody can say
    /// stays on none, so a launch once a login is added puts it on the default. On disk before this returns, since a
    /// power cut that took it back would leave the session on none.
    pub(crate) fn reported_login(
        &self,
        session: &SessionId,
        under: &AgentAccount,
        at: i64,
    ) -> Result<Launched, StoreError> {
        self.lasting(|tx| {
            let ambient_reported = super::super::machine_info::remember_login(tx, session, under, at)?;
            let mut launched = launched_under(tx, session, under)?;
            launched.ambient_reported = ambient_reported;
            Ok(launched)
        })
    }

    #[cfg(test)]
    pub fn launched_under(&self, session: &SessionId, under: &AgentAccount) -> Result<Launched, StoreError> {
        self.lasting(|tx| launched_under(tx, session, under))
    }

    pub fn account(&self, id: &AccountId) -> Result<Option<Account>, StoreError> {
        Ok(account(&lock(&self.reader), id)?)
    }
}

fn launched_under(tx: &Connection, session: &SessionId, under: &AgentAccount) -> rusqlite::Result<Launched> {
    let id = under.logged_in_as();
    let made = match id {
        Some(id) => tx.execute("INSERT INTO accounts (id) VALUES (?) ON CONFLICT (id) DO NOTHING", [id.as_str()])? > 0,
        None => false,
    };
    let on_the_hubs = on_the_hubs(tx, session)?;
    let named = if on_the_hubs { None } else { Some(name_account(tx, session, id)?) };
    let (named_another, named) = named.map_or((false, None), |named| (named.session, named.account));
    let ambient = !on_the_hubs
        && id.is_some()
        && tx.execute(
            "UPDATE chat_execution SET account_source = 'ambient' WHERE chat_id = ? AND account_source IS NULL",
            [session.as_str()],
        )? > 0;
    let account = match (named, id) {
        (Some(record), _) => Some(record),
        (None, Some(id)) if made => Some(account_or_missing(tx, id)?),
        (None, _) => None,
    };
    Ok(Launched { account, session: named_another || ambient, ambient, ambient_reported: None })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) before: Option<AccountId>,
    /// The session's record names another account than it did, or none.
    pub(crate) session: bool,
    /// The record of the account it names now, when naming it brought when the account was last used up to the
    /// session's last send, as [`used_by_session`] says.
    pub(crate) account: Option<Account>,
}

/// A session that named no account comes to name one at its first launch, and what was sent before then counts for
/// that account. One that named one already keeps its sends counted there, so each send counts for one account.
pub(in super::super) fn name_account(
    conn: &Connection,
    session: &SessionId,
    account: Option<&AccountId>,
) -> rusqlite::Result<Named> {
    let before = named(conn, session)?;
    let changed = conn.execute(
        "UPDATE chat_execution SET account_id = ?1 WHERE chat_id = ?2 AND account_id IS NOT ?1",
        params![account.map(AccountId::as_str), session.as_str()],
    )? > 0;
    let account = if changed && before.is_none() && account.is_some() { used_by_session(conn, session)? } else { None };
    Ok(Named { before, session: changed, account })
}

fn named(conn: &Connection, session: &SessionId) -> rusqlite::Result<Option<AccountId>> {
    conn.query_row(
        "SELECT account_id FROM chat_execution WHERE chat_id = ?",
        [session.as_str()],
        OneValue::read::<Option<String>>,
    )
    .optional()
    .map(|account| account.flatten().map(AccountId::from))
}

/// Brings when the session's account was last used up to the session's last send, and returns its record if that
/// changed it. An account used later, in another session, keeps that.
pub(in super::super) fn used_by_session(conn: &Connection, session: &SessionId) -> rusqlite::Result<Option<Account>> {
    let changed = conn.execute(
        "UPDATE accounts SET used_at_ms = chats.user_active_at_ms FROM chats
             JOIN chat_execution ON chat_execution.chat_id = chats.id
             WHERE chats.id = ?1 AND accounts.id = chat_execution.account_id
                 AND chats.user_active_at_ms > coalesce(accounts.used_at_ms, -1)",
        [session.as_str()],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    let id: String =
        conn.query_row("SELECT account_id FROM chat_execution WHERE chat_id = ?", [session.as_str()], OneValue::read)?;
    account(conn, &id.into())
}

/// The record of an account that was just written in the same transaction, so it's there.
pub(in super::super) fn account_or_missing(conn: &Connection, id: &AccountId) -> rusqlite::Result<Account> {
    account(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}
