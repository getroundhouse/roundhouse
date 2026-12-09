use protocol::model::{Account, AccountId, Reserve};

use super::super::{Store, StoreError, lock};
use super::account_or_missing;

impl Store {
    /// Returns its record when that changed it. One that reserves that already is left as it is, so its revision
    /// doesn't move.
    pub fn set_reserve(&self, account: &AccountId, reserve: Option<Reserve>) -> Result<Option<Account>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let percent = reserve.map(Reserve::percent);
        let changed = tx.execute(
            "UPDATE accounts SET reserve_percent = ?2 WHERE id = ?1 AND reserve_percent IS NOT ?2",
            rusqlite::params![account.as_str(), percent],
        )? > 0;
        let record = account_or_missing(&tx, account)?;
        tx.commit()?;
        Ok(changed.then_some(record))
    }
}
