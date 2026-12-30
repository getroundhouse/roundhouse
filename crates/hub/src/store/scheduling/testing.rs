use protocol::model::{ChatId, ClientMessageId, DeviceId, Seq};
use rusqlite::OptionalExtension;

use super::super::{ByColumn, Columns, Store, StoreError, columns, lock, required_json_at, seq_of};
use super::read_schedule;
use crate::scheduling::{Disposition, SavedSchedule};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Scheduled {
    pub(crate) disposition: Disposition,
    pub(crate) logged: Option<Seq>,
    pub(crate) device: Option<DeviceId>,
    pub(crate) has_contents: bool,
}

columns! {
    struct Record { disposition, logged, device, contents = "prompt IS NOT NULL OR source IS NOT NULL OR compaction IS NOT NULL" }
}

impl Store {
    pub(crate) fn scheduled_prompt(&self, chat: &ChatId, id: &ClientMessageId) -> Option<Scheduled> {
        let c = Record::at(0);
        let sql = format!("SELECT {} FROM scheduled_prompts WHERE session_id = ? AND id = ?", Record::LIST);
        lock(&self.reader)
            .query_row(&sql, [chat.as_str(), id.as_str()], |row| {
                Ok(Scheduled {
                    disposition: required_json_at(row, c.disposition)?,
                    logged: row.at::<Option<i64>>(c.logged)?.map(|_| seq_of(row, c.logged)).transpose()?,
                    device: row.at::<Option<String>>(c.device)?.map(DeviceId::from),
                    has_contents: row.at(c.contents)?,
                })
            })
            .optional()
            .unwrap()
    }

    pub(crate) fn saved_schedule(&self, chat: &ChatId) -> Result<SavedSchedule, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        read_schedule(&tx, chat)
    }

    pub(crate) fn last_turn_started(&self, chat: &ChatId) -> Result<Option<i64>, StoreError> {
        let mut conn = lock(&self.reader);
        super::turns::turn_started_at(&conn.transaction()?, chat)
    }
}
