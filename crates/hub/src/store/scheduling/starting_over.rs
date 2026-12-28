use protocol::event::EventBody;
use protocol::event::diagnostic::{Initiator, Report};
use protocol::model::{AgentSessionId, RunId, Seq};

use super::super::events::{forget_conversation, insert_scheduled};
use super::super::{Store, StoreError, seq_column};
use super::rows::read_conversation;
use super::{Schedule, spoken, submit_in};
use crate::scheduling::Submission;

impl Store {
    pub(crate) fn log_restart(&self, chat: &mut Schedule, run: RunId) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, _| {
            let fact = Box::new(Report::RestartRequested { initiator: Initiator::Person });
            insert_scheduled(tx, session, now, Some(run), &EventBody::Diagnostic { fact }, None)?;
            Ok(())
        })
    }

    /// Moves the chat to a new `conversation`, which `prompt` opens. One commit, so no other prompt goes first and a
    /// second client can't retry the same reply. False, with nothing changed, if the chat has gone on since `reply`.
    pub(crate) fn retry_fresh(
        &self,
        chat: &mut Schedule,
        reply: Seq,
        conversation: Option<&AgentSessionId>,
        prompt: &Submission,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, session, now, saved| {
            let running = saved.execution.as_ref().is_some_and(|execution| execution.run.is_some());
            let retry = "SELECT 1 FROM chats WHERE id = ? AND reply_seq = ? AND retry_seq IS NOT NULL";
            let key = (session.as_str(), seq_column(reply));
            if running || !saved.queue.is_empty() || !tx.prepare_cached(retry)?.exists(key)? {
                return Ok(false);
            }
            forget_conversation(tx, session, conversation)?;
            (saved.conversation, saved.mode) = read_conversation(tx, session)?;
            // The goal stays in the old conversation.
            saved.goal = None;
            spoken::typed(tx, session, saved)?;
            submit_in(tx, session, now, saved, prompt)?;
            Ok(true)
        })
    }
}
