use protocol::model::{ChatId, Seq};
use rusqlite::params;

use super::super::still_there::require_chat;
use super::super::{Saved, Store, StoreError, lock, seq_column};

impl Store {
    /// Never past its newest event, so a reply that hasn't come yet can't count as read. It only ever moves forward.
    pub fn mark_read(&self, id: &ChatId, through_seq: Seq) -> Result<bool, StoreError> {
        self.change_reading(
            id,
            "UPDATE chats SET read_seq = MIN(?1, last_seq),
                unread_since = CASE WHEN ?1 >= reply_seq THEN 0 ELSE unread_since END
             WHERE id = ?2 AND read_seq < MIN(?1, last_seq)",
            params![seq_column(through_seq), id.as_str()],
        )
    }

    pub fn mark_unread(&self, id: &ChatId) -> Result<bool, StoreError> {
        self.change_reading(
            id,
            "UPDATE chats SET read_seq = reply_seq - 1 WHERE id = ?1 AND reply_seq > 0 AND read_seq >= reply_seq",
            params![id.as_str()],
        )
    }

    pub(in super::super) fn change_reading(
        &self,
        id: &ChatId,
        update: &str,
        params: impl rusqlite::Params,
    ) -> Result<bool, StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        let changed = conn.execute(update, params)? > 0;
        if !changed {
            require_chat(&conn, id)?;
        }
        let workspace = changed.then(|| super::super::chats::workspace_of(&conn, id)).transpose()?;
        self.commit_rpc(conn, || Saved::Chat(id.clone()))?;
        if let Some(workspace) = workspace {
            self.needs_changed();
            self.meta_changed(id);
            self.chats_changed(&workspace);
        }
        Ok(changed)
    }
}
