use hub_scheduling::Refusal;
use protocol::model::{ClientMessageId, PromptDrop, QueuedCompaction, SessionId};
use protocol::prompt::PromptFrom;
use rusqlite::Transaction;

use super::super::prompts::settled_on;
use super::super::queue::sent_at;
use super::super::{Store, StoreError};
use super::Schedule;
use super::rows::{append_prompt, read_prompt, rewrite_prompt};
use super::submitting::{admit, send};
use crate::scheduling::{Disposition, Ending, PromptRecord, SavedSession};

/// Only a queued prompt can change. The hub can already have sent any other.
impl Store {
    /// It keeps its place, its files and what it's for. `read` says whether its new text asks for a compaction.
    pub(crate) fn edit_prompt(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        text: String,
        editor: PromptFrom,
        read: impl FnOnce(&SavedSession, &PromptRecord) -> Option<QueuedCompaction>,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, session, _, saved| {
            check_editor(tx, session, saved, &editor)?;
            let mut prompt = queued(tx, session, id)?.ok_or(Refusal::Missing)?;
            if prompt.prompt.text == text {
                return Ok(());
            }
            prompt.prompt.text = text;
            if !prompt.prompt.says_or_carries() {
                return Err(Refusal::Empty.into());
            }
            prompt.from = editor;
            prompt.compaction = read(saved, &prompt);
            rewrite_prompt(tx, session, &prompt)?;
            if let Some(waiting) = saved.queue.iter_mut().find(|waiting| waiting.id == *id) {
                *waiting = prompt;
            }
            Ok(())
        })
    }

    /// Taking it out again changes nothing.
    pub(crate) fn withdraw_prompt(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        by: &PromptFrom,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            check_editor(tx, session, saved, by)?;
            let Some(mut prompt) = queued(tx, session, id)? else { return Ok(()) };
            prompt.disposition = Disposition::Ended { how: Ending::Removed };
            rewrite_prompt(tx, session, &prompt)?;
            tx.told(settled_on(tx, session, &prompt, PromptDrop::Removed, now)?);
            prompt.prompt.text.clear();
            prompt.prompt.files.clear();
            rewrite_prompt(tx, session, &prompt)?;
            saved.queue.retain(|waiting| waiting.id != *id);
            Ok(())
        })
    }

    /// It goes as a fresh prompt would, after those already on their way. One that has gone stays as it is.
    pub(crate) fn send_prompt_now(&self, chat: &mut Schedule, id: &ClientMessageId) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, saved| {
            let mut prompt = match queued(tx, session, id) {
                Ok(queued) => queued.ok_or(Refusal::Missing)?,
                Err(StoreError::Refused(Refusal::AlreadySent)) => return Ok(()),
                Err(error) => return Err(error),
            };
            admit(tx, session, saved, &PromptFrom::Person)?;
            send(tx, session, now, saved, &mut prompt)?;
            append_prompt(tx, session, &prompt)?;
            saved.queue.retain(|waiting| waiting.id != *id);
            saved.queue.push(prompt);
            Ok(())
        })
    }
}

/// The person can tidy the queue of a closed chat. An agent can't, since it can no longer send there either.
fn check_editor(
    tx: &Transaction<'_>,
    chat: &SessionId,
    saved: &SavedSession,
    editor: &PromptFrom,
) -> Result<(), StoreError> {
    if matches!(editor, PromptFrom::Session { .. }) { admit(tx, chat, saved, editor) } else { Ok(()) }
}

/// `None` if it was taken out.
fn queued(tx: &Transaction<'_>, chat: &SessionId, id: &ClientMessageId) -> Result<Option<PromptRecord>, StoreError> {
    let Some(prompt) = read_prompt(tx, chat, id)? else {
        let refusal = if sent_at(tx, chat, id)?.is_some() { Refusal::AlreadySent } else { Refusal::Missing };
        return Err(refusal.into());
    };
    match prompt.disposition {
        Disposition::Queued => Ok(Some(prompt)),
        Disposition::Ended { how: Ending::Removed } => Ok(None),
        Disposition::Pending | Disposition::Delivered | Disposition::Ended { .. } => Err(Refusal::AlreadySent.into()),
    }
}
