use hub_scheduling::InMemory;
use protocol::client::reader::ItemId;
use protocol::client::window::{SentPrompt, Waiting};
use protocol::model::{ChatId, OpenApproval, Seq};
use rusqlite::Connection;

use super::batch::{Batch, STORED_LIMIT};
use super::index::{ReaderError, View};
use crate::store::scheduling::WAITING;
use crate::store::{ByColumn, Columns, columns, seq_of};

columns! { struct Recorded { open_approvals, retry_seq } }

impl View<'_> {
    /// Read the chat's record and the items in the same snapshot. A new turn can clear Retry without a log entry.
    pub(super) fn waiting(&self, memory: &InMemory) -> Result<Waiting, ReaderError> {
        // The chat asks for its subagents.
        if self.document.child.is_some() {
            return Ok(Waiting::default());
        }
        let c = Recorded::at(0);
        let (open, retry) = self
            .db
            .prepare_cached(&format!("SELECT {} FROM chats WHERE id=?", Recorded::LIST))?
            .query_row([self.document.chat.as_str()], |row| {
                Ok((row.at::<String>(c.open_approvals)?, row.at::<Option<u64>>(c.retry_seq)?.map(Seq::new)))
            })?;
        let open: Vec<OpenApproval> = serde_json::from_str(&open)?;
        let mut keys = open
            .iter()
            .filter_map(|asked| match self.get(ItemId { seq: asked.seq, member: 0 }) {
                Err(ReaderError::Missing) => None,
                found => Some(found),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut batch = Batch::default();
        batch.load(self, &mut keys, STORED_LIMIT)?;
        let requests = keys.into_iter().map(|key| batch.assemble(key, false)).collect::<Result<_, _>>()?;
        let sent = sent_prompts(self.db, &self.document.chat, memory)?;
        Ok(Waiting { requests, retry, sent })
    }
}

columns! { struct Sent { id, logged, handoff } }

fn sent_prompts(db: &Connection, chat: &ChatId, memory: &InMemory) -> rusqlite::Result<Vec<SentPrompt>> {
    let c = Sent::at(0);
    let sql = format!(
        "SELECT {} FROM scheduled_prompts LEFT JOIN scheduled_sessions USING(session_id)
         WHERE session_id = ? AND {WAITING} AND json_extract(disposition, '$.state') = 'pending' ORDER BY position",
        Sent::LIST
    );
    db.prepare_cached(&sql)?
        .query_map([chat.as_str()], |row| {
            let id = row.at::<String>(c.id)?.into();
            let handoff = row.at::<Option<String>>(c.handoff)?.map(Into::into);
            let state = memory.prompt_state(handoff.as_ref(), &id);
            Ok(SentPrompt { id, logged: seq_of(row, c.logged)?, state })
        })?
        .collect()
}

#[cfg(test)]
impl crate::store::Store {
    pub(crate) fn sent_prompts(
        &self,
        chat: &ChatId,
        memory: &InMemory,
    ) -> Result<Vec<SentPrompt>, crate::store::StoreError> {
        Ok(sent_prompts(&self.reader.lock(), chat, memory)?)
    }
}
