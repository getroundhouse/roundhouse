//! Closing a chat ends what follows it or waits on it.

use protocol::model::{AttachmentId, ChatId};
use rusqlite::{Transaction, params};

use super::super::drafts::forget_drafts;
use super::super::follows::{Judged, chats, stopped_on};
use super::super::{OneValue, Saved, Store, StoreError, computer_grants, current_rev, lock, starts};
use super::chat::{Chat, chat_on};

fn chat_closed_on(tx: &Transaction<'_>, id: &ChatId, at_ms: i64) -> Result<Judged, StoreError> {
    let mut told = starts::chat_closed_on(tx, id, at_ms)?;
    told.extend(chats::closed_on(tx, id, at_ms)?);
    Ok(told)
}

pub(in crate::store) fn change_closed_on(
    tx: &Transaction<'_>,
    id: &ChatId,
    closed_at_ms: Option<i64>,
) -> Result<(Vec<AttachmentId>, Judged), StoreError> {
    let told = match closed_at_ms {
        Some(at_ms) => {
            computer_grants::chat_closed_on(tx, id)?;
            let mut told = stopped_on(tx, id, at_ms)?;
            told.extend(chat_closed_on(tx, id, at_ms)?);
            told
        }
        None => Judged::default(),
    };
    let changed = tx.execute(
        "UPDATE chats SET closed_at_ms = ?1 WHERE id = ?2 AND (closed_at_ms IS NULL) <> (?1 IS NULL)",
        params![closed_at_ms, id.as_str()],
    )?;
    let let_go_of = match closed_at_ms {
        Some(at_ms) if changed > 0 => forget_drafts(tx, id, at_ms)?,
        _ => Vec::new(),
    };
    Ok((let_go_of, told))
}

impl Store {
    /// The same writer admits prompts. An in-flight launch can still produce a first event.
    pub(crate) fn delete_unused_chat(
        &self,
        id: &ChatId,
    ) -> Result<Option<(Chat, protocol::model::Rev, Judged)>, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let chat = chat_on(&tx, id)?;
        let unfinished = super::super::scheduling::unfinished("?1");
        let query = format!("SELECT EXISTS(SELECT 1 FROM events WHERE session_id = ?1) OR {unfinished}");
        let used: bool = tx.prepare_cached(&query)?.query_row([id.as_str()], OneValue::read)?;
        if used {
            return Ok(None);
        }
        let told = chat_closed_on(&tx, id, self.clock.now_ms())?;
        tx.execute("DELETE FROM attachments WHERE session_id = ?", [id.as_str()])?;
        tx.execute("DELETE FROM chats WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        self.commit_rpc(tx, || Saved::Chat(id.clone()))?;
        self.starts_changed(&chat.started_by);
        self.chat_deleted(id);
        self.chats_changed(&chat.workspace_id);
        Ok(Some((chat, rev, told)))
    }
}
