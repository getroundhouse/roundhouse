//! Closing a chat, or deleting one nothing was sent in, which ends what follows it or waits on it.

use protocol::model::{AttachmentId, Rev, Session, SessionId};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use super::super::drafts::forget_drafts;
use super::super::follows::{Judged, call_off_chat_follows_on, chats};
use super::super::operations::Pending;
use super::super::{Columns, OneValue, Saved, Store, StoreError, current_rev, lock, starts};
use super::session_rows::{SessionColumns, session_from_row};

fn chat_closed_on(tx: &rusqlite::Connection, id: &SessionId, at_ms: i64) -> Result<Judged, StoreError> {
    let mut told = starts::chat_closed_on(tx, id, at_ms)?;
    told.extend(chats::closed_on(tx, id, at_ms)?);
    Ok(told)
}

impl Store {
    /// Closes the session, or opens it again with `None`. Its draft goes as it closes, with any answer being typed, and
    /// each file the draft named that nothing else will send, which this returns, so the caller lets go of their bytes
    /// too. Its follows are called off, and its agent hears of each told through the queue if it goes on, once it's
    /// opened again. Closing the chat a start made before its agent has the prompt ends the follow of the start, which
    /// this returns what it told of. One transaction, so a draft kept meanwhile either comes first and goes too, or
    /// finds the session closed.
    pub fn set_session_closed(
        &self,
        id: &SessionId,
        closed_at_ms: Option<i64>,
    ) -> Result<(Vec<AttachmentId>, Judged), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let told = match closed_at_ms {
            Some(at_ms) => {
                super::super::archive_after_turn::cancel_for_chat(&tx, id)?;
                call_off_chat_follows_on(&tx, id, at_ms)?;
                chat_closed_on(&tx, id, at_ms)?
            }
            None => Judged::default(),
        };
        tx.execute("UPDATE sessions SET closed_at_ms = ? WHERE id = ?", params![closed_at_ms, id.as_str()])?;
        let let_go_of = if let Some(at_ms) = closed_at_ms { forget_drafts(&tx, id, at_ms)? } else { Vec::new() };
        // A used chat still has to stop its agent. A retry must never try to close it again.
        self.commit_rpc(tx, || match closed_at_ms {
            Some(_) => Saved::Unconfirmed(Pending::StopAfterClose),
            None => Saved::Session(id.clone()),
        })?;
        Ok((let_go_of, told))
    }

    /// Deletes the session if it's unused, with what it knows of any files added to it, and returns it as it last was,
    /// with what deleting it told, as closing it does. `None`, leaving it be, once anything has been sent. One
    /// transaction, so a prompt being recorded either comes first and keeps the session, or finds it gone.
    pub fn delete_unused_session(&self, id: &SessionId) -> Result<Option<(Session, Rev, Judged)>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(stored) = tx
            .query_row(
                &format!("SELECT {} FROM sessions WHERE id = ?", SessionColumns::LIST),
                [id.as_str()],
                session_from_row,
            )
            .optional()?
        else {
            return Err(StoreError::NotFound { kind: "session", id: id.to_string() });
        };
        let logged: bool =
            tx.query_row("SELECT EXISTS (SELECT 1 FROM events WHERE session_id = ?)", [id.as_str()], OneValue::read)?;
        if logged || !stored.session.queued.is_empty() {
            return Ok(None);
        }
        let told = chat_closed_on(&tx, id, self.clock.now_ms())?;
        tx.execute("DELETE FROM attachments WHERE session_id = ?", [id.as_str()])?;
        tx.execute("DELETE FROM sessions WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        self.commit_rpc(tx, || Saved::Session(id.clone()))?;
        Ok(Some((stored.session, rev, told)))
    }
}
