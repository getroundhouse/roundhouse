//! Closing a chat, or deleting one nothing was sent in, which ends what follows it or waits on it.

use protocol::model::{AttachmentId, Rev, Session, SessionId};
use rusqlite::{Transaction, TransactionBehavior, params};

use super::super::drafts::forget_drafts;
use super::super::follows::{Judged, chats, stopped_on};
use super::super::{OneValue, Saved, Store, StoreError, computer_grants, current_rev, lock, scheduling, starts};
use super::session_rows::session_on;

fn chat_closed_on(tx: &Transaction<'_>, id: &SessionId, at_ms: i64) -> Result<Judged, StoreError> {
    let mut told = starts::chat_closed_on(tx, id, at_ms)?;
    told.extend(chats::closed_on(tx, id, at_ms)?);
    Ok(told)
}

pub(in crate::store) fn change_closed_on(
    tx: &Transaction<'_>,
    id: &SessionId,
    closed_at_ms: Option<i64>,
) -> Result<(Vec<AttachmentId>, Judged), StoreError> {
    let told = match closed_at_ms {
        Some(at_ms) => {
            super::super::archive_after_turn::cancel_for_chat(tx, id)?;
            computer_grants::chat_closed_on(tx, id)?;
            let mut told = stopped_on(tx, id, at_ms)?;
            told.extend(chat_closed_on(tx, id, at_ms)?);
            told
        }
        None => Judged::default(),
    };
    tx.execute("UPDATE chats SET closed_at_ms = ? WHERE id = ?", params![closed_at_ms, id.as_str()])?;
    let let_go_of = if let Some(at_ms) = closed_at_ms { forget_drafts(tx, id, at_ms)? } else { Vec::new() };
    Ok((let_go_of, told))
}

impl Store {
    /// Deletes the session if it's unused, with what it knows of any files added to it, and returns it as it last was,
    /// with what deleting it told, as closing it does. `None`, leaving it be, once anything has been sent. One
    /// transaction, so a prompt being recorded either comes first and keeps the session, or finds it gone.
    pub fn delete_unused_session(&self, id: &SessionId) -> Result<Option<(Session, Rev, Judged)>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored = session_on(&tx, id)?;
        let logged: bool =
            tx.query_row("SELECT EXISTS (SELECT 1 FROM events WHERE session_id = ?)", [id.as_str()], OneValue::read)?;
        if logged || !stored.session.queued.is_empty() || scheduling::chat_has_waiting_prompt(&tx, id)? {
            return Ok(None);
        }
        let told = chat_closed_on(&tx, id, self.clock.now_ms())?;
        tx.execute("DELETE FROM attachments WHERE session_id = ?", [id.as_str()])?;
        tx.execute("DELETE FROM chats WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        self.commit_rpc(tx, || Saved::Session(id.clone()))?;
        Ok(Some((stored.session, rev, told)))
    }
}
