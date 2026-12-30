use protocol::client::background::BackgroundWork;
use protocol::model::ChatId;
use rusqlite::OptionalExtension as _;

use super::follows::open_for_chat_on;
use super::{OneValue, Scan, Store, StoreError, required_json_at};

impl Store {
    pub(crate) fn background(&self, scan: &Scan, id: &ChatId) -> Result<BackgroundWork, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let tasks = tx
            .prepare_cached(
                "SELECT CASE WHEN execution IS NULL THEN '[]' ELSE json_extract(execution, '$.tasks') END FROM chats
                 LEFT JOIN scheduled_sessions ON session_id = id WHERE id = ?",
            )?
            .query_row([id.as_str()], |row| required_json_at(row, OneValue))
            .optional()?
            .ok_or(StoreError::ChatGone)?;
        scan.check()?;
        let follows = open_for_chat_on(&tx, id)?;
        Ok(BackgroundWork { tasks, follows: follows.into_iter().map(Into::into).collect() })
    }
}
