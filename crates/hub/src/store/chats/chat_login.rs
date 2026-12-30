#[cfg(test)]
use protocol::model::Account;
use protocol::model::{AccountId, AccountSource, AgentKind, ChatId};
use rusqlite::{Connection, OptionalExtension as _, Transaction};

#[cfg(test)]
use super::super::Store;
use super::super::accounts::{Named, name_account};
use super::super::{ByColumn, Columns, OneValue, StoreError, columns, maybe_text_at, text_at};

/// The login for a chat, read from its account and source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChatLogin {
    /// The chat's next launch takes its kind's default: the hub's login for an added default, or the ambient one while
    /// its kind has none. A record on the hub's login that names no account is this too, so that launch fills it in.
    NoneYet,
    /// The ambient login, whatever the workspace's machine has, so no launch is handed one, whatever the default is.
    Ambient,
    /// The login the hub holds for this account, which every launch is handed, or can't launch without.
    Hub(AccountId),
}

impl ChatLogin {
    pub(crate) fn of(source: Option<AccountSource>, account: Option<&AccountId>) -> ChatLogin {
        match (source, account) {
            (Some(AccountSource::Ambient), _) => ChatLogin::Ambient,
            (Some(AccountSource::Hub), Some(account)) => ChatLogin::Hub(account.clone()),
            // Only a newer hub could write a source this one doesn't know, and this one refuses a newer hub's database,
            // so it never reads one.
            (None | Some(AccountSource::Hub | AccountSource::Unknown), _) => ChatLogin::NoneYet,
        }
    }
}

/// Whether it names the account yet or not. What such a record names only a move changes, so filing what a run under
/// another login is under leaves it. `false` without a row.
pub(in super::super) fn on_the_hubs(conn: &Connection, chat: &ChatId) -> rusqlite::Result<bool> {
    let says = conn.query_row(
        "SELECT account_source IS 'hub' FROM chat_execution WHERE chat_id = ?",
        [chat.as_str()],
        OneValue::read,
    );
    Ok(says.optional()?.unwrap_or(false))
}

columns! { struct LoginColumns { account_source, account_id } then { agent } }

fn login(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatLogin> {
    let c = LoginColumns::at(0);
    let source = maybe_text_at(row, c.account_source)?;
    let account = row.at::<Option<String>>(c.account_id)?.map(AccountId::from);
    Ok(ChatLogin::of(source, account.as_ref()))
}

pub(super) fn login_on(conn: &Connection, id: &ChatId) -> Result<(AgentKind, ChatLogin), StoreError> {
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", LoginColumns::LIST);
    Ok(conn
        .prepare_cached(&query)?
        .query_row([id.as_str()], |row| Ok((text_at(row, LoginColumns::at(0).agent)?, login(row)?)))?)
}

pub(in super::super) fn chat_login_of(conn: &Connection, chat: &ChatId) -> rusqlite::Result<Option<ChatLogin>> {
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", LoginColumns::ROW);
    conn.prepare_cached(&query)?.query_row([chat.as_str()], login).optional()
}

/// Initial placement and later moves share the same account transition. A manual move clears Automatic placement.
pub(in super::super) fn assign_chat_account(
    tx: &Transaction<'_>,
    id: &ChatId,
    account: &AccountId,
    automatic: bool,
) -> Result<Named, StoreError> {
    tx.execute(
        "UPDATE chat_execution SET account_source = 'hub', placed_automatically = ?2, needs_an_account = 0
             WHERE chat_id = ?1 AND (account_source IS NOT 'hub' OR placed_automatically != ?2 OR needs_an_account)",
        rusqlite::params![id.as_str(), automatic],
    )?;
    Ok(name_account(tx, id, Some(account))?)
}

#[cfg(test)]
impl Store {
    pub(crate) fn assign_chat_account(&self, id: &ChatId, account: &AccountId) -> Result<Option<Account>, StoreError> {
        self.transaction(|tx| Ok(assign_chat_account(tx, id, account, false)?.account))
    }
}
