use protocol::event::diagnostic::SuppliedLogin;
use protocol::model::{Account, AccountId, RunId, SessionId};
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::super::accounts::name_account;
use super::super::sessions::{on_the_hubs, session_login_of};
use super::super::{OneValue, SessionLogin, Store, StoreError, lock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    /// Its kind's default account, or none: it's on an account already.
    ByDefault,
    /// Automatic, which its record says from here.
    Automatically,
}

/// The login a launch was prepared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LaunchLogin {
    /// What the session was on as it was chosen.
    pub(crate) on: SessionLogin,
    /// `None` runs it under its machine's own login.
    pub(crate) given: Option<(AccountId, Placed)>,
    /// What the chat's log says of it once the agent starts.
    pub(crate) supplied: SuppliedLogin,
    /// Automatic found none to give, so only an agent that's already running can take what's sent.
    pub(crate) no_account_to_spare: bool,
}

/// Records the account of a launch before it's sent, in the transaction that gives `run` its number, so the hub always
/// knows whose login a run has. A session without a login is `placed` on this account, and keeps it even when the
/// launch fails. Returns the account if that brought when it was last used up to the session's last send.
pub(in crate::store) fn record_run_login(
    tx: &Transaction<'_>,
    session: &SessionId,
    run: RunId,
    account: &AccountId,
    placed: Option<Placed>,
) -> Result<Option<Account>, StoreError> {
    let on = session_login_of(tx, session)?;
    tx.execute(
        "INSERT INTO runs_under_logins (session_id, run, account_id) VALUES (?, ?, ?)",
        params![session.as_str(), run.get().cast_signed(), account.as_str()],
    )?;
    let Some(placed) = placed.filter(|_| on == Some(SessionLogin::NoneYet)) else { return Ok(None) };
    // Only where it changes, since the revision moves on whatever sets it, even to what it was.
    tx.execute(
        "UPDATE chat_execution SET account_source = 'hub' WHERE chat_id = ? AND account_source IS NOT 'hub'",
        [session.as_str()],
    )?;
    // On an account now, so it no longer needs one.
    tx.execute(
        "UPDATE chat_execution SET placed_automatically = ?2, needs_an_account = 0
             WHERE chat_id = ?1 AND (placed_automatically != ?2 OR needs_an_account)",
        params![session.as_str(), placed == Placed::Automatically],
    )?;
    Ok(name_account(tx, session, Some(account))?.account)
}

impl Store {
    #[cfg(test)]
    pub(crate) fn record_run_login(
        &self,
        session: &SessionId,
        run: RunId,
        account: &AccountId,
        placed: Placed,
    ) -> Result<Option<Account>, StoreError> {
        self.transaction(|tx| record_run_login(tx, session, run, account, Some(placed)))
    }

    /// `None` if it gave it none, so the run is under its machine's own login, which is never one the hub holds.
    pub(crate) fn run_login(&self, session: &SessionId, run: RunId) -> Result<Option<AccountId>, StoreError> {
        Ok(given(&lock(&self.reader), session, run)?)
    }
}

/// Marks the session as needing an account, since Automatic found none with usage to spare. `false` if it's on one.
pub(in crate::store) fn needs_an_account(tx: &Transaction<'_>, session: &SessionId) -> Result<bool, StoreError> {
    if session_login_of(tx, session)? != Some(SessionLogin::NoneYet) {
        return Ok(false);
    }
    // Only where it changes, since the revision moves on whatever sets it.
    let set = "UPDATE chat_execution SET needs_an_account = 1 WHERE chat_id = ? AND NOT needs_an_account";
    tx.execute(set, [session.as_str()])?;
    Ok(true)
}

/// Once `run` has started. A run with no such record wasn't given one, so a session that isn't on the hub's login stops
/// naming an account an earlier launch was given the login of, and its worker is asked. One on the hub's login goes on
/// naming its account, as [`on_the_hubs`] says. The logins of its earlier runs are forgotten, since only the one going
/// is asked which account it's under.
pub(in crate::store) fn file_run_login(
    tx: &Transaction<'_>,
    session: &SessionId,
    run: RunId,
) -> Result<(), StoreError> {
    if given(tx, session, run)?.is_none() && !on_the_hubs(tx, session)? {
        tx.execute(
            "UPDATE chat_execution SET account_id = NULL
                 WHERE chat_id = ? AND account_id IN (SELECT id FROM accounts WHERE login_agent IS NOT NULL)",
            [session.as_str()],
        )?;
    }
    tx.execute(
        "DELETE FROM runs_under_logins WHERE session_id = ? AND run != ?",
        params![session.as_str(), run.get().cast_signed()],
    )?;
    Ok(())
}

fn given(conn: &Connection, session: &SessionId, run: RunId) -> rusqlite::Result<Option<AccountId>> {
    conn.query_row(
        "SELECT account_id FROM runs_under_logins WHERE session_id = ? AND run = ?",
        params![session.as_str(), run.get().cast_signed()],
        OneValue::read::<String>,
    )
    .optional()
    .map(|account| account.map(AccountId::from))
}
