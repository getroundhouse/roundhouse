use protocol::client::chats::{ChatMeta, ChatReading};
use protocol::model::{ChatId, Title};
use rusqlite::OptionalExtension as _;

use super::{ByColumn, Columns, Scan, Store, StoreError, columns, seq_of};

columns! {
    struct Meta { workspace_id, title, closed_at_ms, reply_seq, read_seq }
}

impl Store {
    pub(crate) fn chat_meta(&self, scan: &Scan, id: &ChatId) -> Result<ChatMeta, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let c = Meta::at(0);
        let query = format!("SELECT {} FROM chats WHERE id = ?", Meta::LIST);
        reader
            .prepare_cached(&query)?
            .query_row([id.as_str()], |row| {
                Ok(ChatMeta {
                    id: id.clone(),
                    workspace_id: row.at::<String>(c.workspace_id)?.into(),
                    title: row.at::<Option<String>>(c.title)?.map(Title::stored),
                    closed_at_ms: row.at(c.closed_at_ms)?,
                    reading: ChatReading { reply_seq: seq_of(row, c.reply_seq)?, read_seq: seq_of(row, c.read_seq)? },
                })
            })
            .optional()?
            .ok_or(StoreError::ChatGone)
    }
}
