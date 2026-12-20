use protocol::model::{Account, AccountId, RunId, SessionId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::accounts::name_account;
use super::super::sessions::{forgets_cache, on_the_hubs, session_login_of};
use super::super::{OneValue, SessionLogin, Store, StoreError, lock};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunLogin {
    /// If it gave it one.
    pub(crate) account: Option<AccountId>,
    /// It no longer names an earlier launch's account.
    pub(crate) session_changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    /// Its kind's default account, or none: it's on an account already.
    ByDefault,
    /// Automatic, which its record says from here.
    Automatically,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Recorded {
    /// The one it was on, or, for one on none yet, the hub's for the launch's account.
    pub(crate) on: SessionLogin,
    pub(crate) session_changed: bool,
    /// Whether the session's cache is to be forgotten, as [`forgets_cache`] says.
    pub(crate) forgot_cache: bool,
    /// When the session came to name the account and that brought when it was last used up to the session's last send.
    pub(crate) account_changed: Option<Account>,
}

impl Store {
    /// Puts a session on none yet on the hub's login for `account`, as its first launch does, and forgets another
    /// account's cache, as a move does. Made before the launch is sent, and on disk before this returns, so no agent
    /// runs under a login the hub gave it without the hub's record of whose it is. A launch that then fails leaves the
    /// session on `account`, as one that starts does.
    pub(crate) fn record_run_login(
        &self,
        session: &SessionId,
        run: RunId,
        account: &AccountId,
        placed: Placed,
    ) -> Result<Recorded, StoreError> {
        self.lasting(|tx| {
            tx.execute(
                "INSERT INTO runs_under_logins (session_id, run, account_id) VALUES (?, ?, ?)",
                params![session.as_str(), run.get().cast_signed(), account.as_str()],
            )?;
            let (session_changed, forgot_cache, account_changed) =
                if session_login_of(tx, session)? == Some(SessionLogin::NoneYet) {
                    // Only where it changes, since the revision moves on whatever sets it, even to what it was.
                    let put = tx.execute(
                        "UPDATE chat_execution SET account_source = 'hub' WHERE chat_id = ? AND account_source IS NOT 'hub'",
                        [session.as_str()],
                    )? > 0;
                    // On an account now, so it no longer needs one.
                    let automatically = tx.execute(
                        "UPDATE chat_execution SET placed_automatically = ?2, needs_an_account = 0
                             WHERE chat_id = ?1 AND (placed_automatically != ?2 OR needs_an_account)",
                        params![session.as_str(), placed == Placed::Automatically],
                    )? > 0;
                    let named = name_account(tx, session, Some(account))?;
                    let forgot_cache = forgets_cache(named.before.as_ref(), account);
                    (put || automatically || named.session, forgot_cache, named.account)
                } else {
                    (false, false, None)
                };
            // The run's row, just inserted, names the session's login, which it can't outlive.
            let on = session_login_of(tx, session)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            Ok(Recorded { on, session_changed, forgot_cache, account_changed })
        })
    }

    /// Marks the session as needing an account, since Automatic found none with usage to spare, and says whether that
    /// changed it. Only while it's on none, and only where it changes, since the revision moves on whatever sets it.
    pub(crate) fn needs_an_account(&self, session: &SessionId) -> Result<bool, StoreError> {
        self.lasting(|tx| {
            if session_login_of(tx, session)? != Some(SessionLogin::NoneYet) {
                return Ok(false);
            }
            let set = "UPDATE chat_execution SET needs_an_account = 1 WHERE chat_id = ? AND NOT needs_an_account";
            Ok(tx.execute(set, [session.as_str()])? > 0)
        })
    }

    /// `None` if it gave it none, so the run is under its machine's own login, which is never one the hub holds.
    pub(crate) fn run_login(&self, session: &SessionId, run: RunId) -> Result<Option<AccountId>, StoreError> {
        Ok(given(&lock(&self.reader), session, run)?)
    }

    /// A run with no such record wasn't given one, so a session that isn't on the hub's login stops naming an account
    /// an earlier launch was given the login of, and its worker is asked. One on the hub's login goes on naming its
    /// account, as [`on_the_hubs`] says. In one transaction, so the session's record never names the account of a login
    /// its agent wasn't given, but for the one it's on.
    pub(crate) fn file_run_login(&self, session: &SessionId, run: RunId) -> Result<RunLogin, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let account = given(&tx, session, run)?;
        let session_changed = account.is_none()
            && !on_the_hubs(&tx, session)?
            && tx.execute(
                "UPDATE chat_execution SET account_id = NULL
                     WHERE chat_id = ? AND account_id IN (SELECT id FROM accounts WHERE login_agent IS NOT NULL)",
                [session.as_str()],
            )? > 0;
        tx.commit()?;
        Ok(RunLogin { account, session_changed })
    }

    /// Forgets the logins of the session's runs other than `run`, once a worker has said `run` is the session's agent,
    /// since only the one going is asked which account it's under.
    pub(crate) fn forget_other_run_logins(&self, session: &SessionId, run: RunId) -> Result<(), StoreError> {
        lock(&self.writer).execute(
            "DELETE FROM runs_under_logins WHERE session_id = ? AND run != ?",
            params![session.as_str(), run.get().cast_signed()],
        )?;
        Ok(())
    }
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
