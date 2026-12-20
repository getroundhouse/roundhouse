//! How many chats are at work on each account, which Automatic shares an account's usage among.

use std::collections::HashMap;

use protocol::model::{AccountId, SessionStatus};

use super::super::{ByColumn, Columns, Store, StoreError, columns, lock, text_of};

impl Store {
    /// How many chats are at work on each account: only open chats on the hub's login that are on a turn, working or
    /// waiting on the person. An account with none isn't listed.
    pub(crate) fn at_work_on_accounts(&self) -> Result<HashMap<AccountId, usize>, StoreError> {
        columns! {
            struct AtWork { account_id, chats = "count(*)" }
        }
        let c = AtWork::at(0);
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM chats JOIN chat_execution ON chat_execution.chat_id = chats.id
                 WHERE account_source = 'hub' AND account_id IS NOT NULL AND closed_at_ms IS NULL
                     AND status IN (?, ?)
                 GROUP BY account_id",
            AtWork::LIST
        ))?;
        let rows = statement
            .query_map([text_of(&SessionStatus::Running), text_of(&SessionStatus::WaitingApproval)], |row| {
                Ok((AccountId::from(row.at::<String>(c.account_id)?), row.at::<usize>(c.chats)?))
            })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
