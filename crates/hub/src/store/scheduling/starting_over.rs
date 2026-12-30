use protocol::event::EventBody;
use protocol::event::diagnostic::{Initiator, Report};
use protocol::model::{AgentConversationId, ChatId, RunId, Seq};
use rusqlite::Connection;

use super::super::events::{forget_conversation, insert_scheduled};
use super::super::{Store, StoreError, lock, seq_column};
use super::rows::read_conversation;
use super::{Activity, Schedule, spoken, submit_in};
use crate::scheduling::Submission;

fn retryable(conn: &Connection, id: &ChatId, reply: Seq) -> Result<bool, StoreError> {
    let query = "SELECT 1 FROM chats WHERE id = ? AND reply_seq = ? AND retry_seq IS NOT NULL";
    Ok(conn.prepare_cached(query)?.exists((id.as_str(), seq_column(reply)))?)
}

impl Store {
    /// Check before ending the old run. The chat checks again when it commits the new prompt.
    pub(crate) fn retry_target(&self, id: &ChatId, reply: Seq) -> Result<(Activity, bool), StoreError> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        Ok((Activity::read(&tx, id)?, retryable(&tx, id, reply)?))
    }

    pub(crate) fn log_restart(&self, chat: &mut Schedule, run: RunId) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, _| {
            let fact = Box::new(Report::RestartRequested { initiator: Initiator::Person });
            insert_scheduled(tx, chat, now, Some(run), &EventBody::Diagnostic { fact }, None)?;
            Ok(())
        })
    }

    /// Moves the chat to a new `conversation`, which `prompt` opens. One commit, so no other prompt goes first and a
    /// second client can't retry the same reply. False, with nothing changed, if the chat has gone on since `reply`.
    pub(crate) fn retry_fresh(
        &self,
        chat: &mut Schedule,
        reply: Seq,
        conversation: Option<&AgentConversationId>,
        prompt: &Submission,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            if saved.run().is_some() || !saved.queue.is_empty() || !retryable(tx, chat, reply)? {
                return Ok(false);
            }
            forget_conversation(tx, chat, conversation)?;
            (saved.conversation, saved.mode) = read_conversation(tx, chat)?;
            // The goal stays in the old conversation.
            saved.goal = None;
            spoken::typed(tx, chat, saved)?;
            submit_in(tx, chat, now, saved, prompt)?;
            Ok(true)
        })
    }
}
