use protocol::model::{Account, AccountId, AccountSource, Session, SessionId};
use rusqlite::{Connection, OptionalExtension as _, Transaction};

#[cfg(test)]
use super::super::Store;
use super::super::accounts::name_account;
use super::super::{ByColumn, Columns, OneValue, StoreError, columns, maybe_text_at};

/// The record keeps [`Session::account_source`] and its account apart, as the protocol does, and this is where the hub
/// reads them as one, as [`Session::hub_account`] does for a client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SessionLogin {
    /// The chat's next launch takes its kind's default: the hub's login for an added default, or the ambient one while
    /// its kind has none. A record on the hub's login that names no account is this too, so that launch fills it in.
    NoneYet,
    /// The ambient login, whatever the workspace's machine has, so no launch is handed one, whatever the default is.
    Ambient,
    /// The login the hub holds for this account, which every launch is handed, or can't launch without.
    Hub(AccountId),
}

impl SessionLogin {
    pub(crate) fn of(source: Option<AccountSource>, account: Option<&AccountId>) -> SessionLogin {
        match (source, account) {
            (Some(AccountSource::Ambient), _) => SessionLogin::Ambient,
            (Some(AccountSource::Hub), Some(account)) => SessionLogin::Hub(account.clone()),
            // Only a newer hub could write a source this one doesn't know, and this one refuses a newer hub's database,
            // so it never reads one.
            (None | Some(AccountSource::Hub | AccountSource::Unknown), _) => SessionLogin::NoneYet,
        }
    }

    pub(crate) fn of_record(session: &Session) -> SessionLogin {
        SessionLogin::of(session.account_source, session.account.as_ref())
    }
}

/// Whether it names the account yet or not. What such a record names only a move changes, so filing what a run under
/// another login is under leaves it. `false` without a row.
pub(in super::super) fn on_the_hubs(conn: &Connection, session: &SessionId) -> rusqlite::Result<bool> {
    let says = conn.query_row(
        "SELECT account_source IS 'hub' FROM chat_execution WHERE chat_id = ?",
        [session.as_str()],
        OneValue::read,
    );
    Ok(says.optional()?.unwrap_or(false))
}

/// `None` without a row.
pub(in super::super) fn session_login_of(
    conn: &Connection,
    session: &SessionId,
) -> rusqlite::Result<Option<SessionLogin>> {
    columns! {
        struct LoginColumns { account_source, account_id }
    }
    let c = LoginColumns::at(0);
    conn.query_row(
        &format!("SELECT {} FROM chat_execution WHERE chat_id = ?", LoginColumns::LIST),
        [session.as_str()],
        |row| {
            let source = maybe_text_at(row, c.account_source)?;
            let account = row.at::<Option<String>>(c.account_id)?.map(AccountId::from);
            Ok(SessionLogin::of(source, account.as_ref()))
        },
    )
    .optional()
}

/// Call once no agent is running on the previous login. A manual move clears Automatic placement. Returns the account
/// if that brought when it was last used up to the session's last send.
pub(in super::super) fn move_session(
    tx: &Transaction<'_>,
    id: &SessionId,
    account: &AccountId,
) -> Result<Option<Account>, StoreError> {
    tx.execute(
        "UPDATE chat_execution SET account_source = 'hub' WHERE chat_id = ? AND account_source IS NOT 'hub'",
        [id.as_str()],
    )?;
    tx.execute(
        "UPDATE chat_execution SET placed_automatically = 0, needs_an_account = 0
             WHERE chat_id = ? AND (placed_automatically OR needs_an_account)",
        [id.as_str()],
    )?;
    Ok(name_account(tx, id, Some(account))?.account)
}

#[cfg(test)]
impl Store {
    pub(crate) fn move_session(&self, id: &SessionId, account: &AccountId) -> Result<Option<Account>, StoreError> {
        self.transaction(|tx| move_session(tx, id, account))
    }
}
