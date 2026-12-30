use hub_scheduling::Refusal;
use protocol::model::{ChatId, ClientMessageId, PromptDrop, QueuedCompaction};
use protocol::prompt::PromptFrom;
use rusqlite::Transaction;

use super::super::prompts::settled_on;
use super::super::{Fact, Store, StoreError};
use super::logged::receipt;
use super::rows::{append_prompt, rewrite_prompt, settle_prompt};
use super::submitting::{admit, send};
use super::{MessageDelivery, Schedule};
use crate::scheduling::{Disposition, Ending, PromptEdit, PromptEditor, PromptRecord, SavedSchedule};

/// Only a queued prompt can change. The hub can already have sent any other.
impl Store {
    /// It keeps its place, its files and what it's for. `read` says whether its new text asks for a compaction.
    pub(crate) fn edit_prompt(
        &self,
        chat: &mut Schedule,
        edit: PromptEdit,
        read: impl FnOnce(&SavedSchedule, &PromptRecord) -> Option<QueuedCompaction>,
    ) -> Result<u64, StoreError> {
        chat.change(self, |tx, chat, _, saved| {
            let PromptEdit { id, revision, text, editor } = edit;
            let (editor, device) = match editor {
                PromptEditor::Person(device) => (PromptFrom::Person, Some(device)),
                PromptEditor::Chat(chat) => (PromptFrom::Chat { chat }, None),
            };
            check_editor(tx, chat, saved, &editor)?;
            let mut prompt = queued(tx, chat, saved, &id)?.ok_or(Refusal::Missing)?;
            if prompt.prompt.text == text {
                return Ok(prompt.revision);
            }
            if prompt.revision != revision {
                return Err(Refusal::EditConflict.into());
            }
            prompt.revision += 1;
            prompt.prompt.text = text;
            if !prompt.prompt.says_or_carries() {
                return Err(Refusal::Empty.into());
            }
            prompt.from = editor;
            prompt.device = device;
            prompt.compaction = read(saved, &prompt);
            rewrite_prompt(tx, chat, &prompt)?;
            tx.changed(Fact::Queue);
            let revision = prompt.revision;
            if let Some(waiting) = saved.queue.iter_mut().find(|waiting| waiting.id == id) {
                *waiting = prompt;
            }
            Ok(revision)
        })
    }

    /// Taking it out again changes nothing.
    pub(crate) fn withdraw_prompt(
        &self,
        chat: &mut Schedule,
        id: &ClientMessageId,
        by: &PromptFrom,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            check_editor(tx, chat, saved, by)?;
            let Some(mut prompt) = queued(tx, chat, saved, id)? else { return Ok(()) };
            prompt.disposition = Disposition::Ended { how: Ending::Removed };
            settle_prompt(tx, chat, &prompt)?;
            tx.changed(Fact::Queue);
            tx.told(settled_on(tx, chat, &prompt, PromptDrop::Removed, now)?);
            saved.queue.retain(|waiting| waiting.id != *id);
            Ok(())
        })
    }

    /// It goes as a fresh prompt would, after those already on their way. One that has gone stays as it is.
    pub(crate) fn send_prompt_now(&self, chat: &mut Schedule, id: &ClientMessageId) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let mut prompt = match queued(tx, chat, saved, id) {
                Ok(queued) => queued.ok_or(Refusal::Missing)?,
                Err(StoreError::Refused(Refusal::AlreadySent)) => return Ok(()),
                Err(error) => return Err(error),
            };
            admit(tx, chat, saved, &PromptFrom::Person)?;
            send(tx, chat, now, saved, &mut prompt)?;
            append_prompt(tx, chat, &prompt)?;
            tx.changed(Fact::Queue);
            tx.changed(Fact::Work);
            saved.queue.retain(|waiting| waiting.id != *id);
            saved.queue.push(prompt);
            Ok(())
        })
    }
}

/// The person can tidy the queue of a closed chat. An agent can't, since it can no longer send there either.
fn check_editor(
    tx: &Transaction<'_>,
    chat: &ChatId,
    saved: &SavedSchedule,
    editor: &PromptFrom,
) -> Result<(), StoreError> {
    if matches!(editor, PromptFrom::Chat { .. }) { admit(tx, chat, saved, editor) } else { Ok(()) }
}

/// `None` if it was taken out.
fn queued(
    tx: &Transaction<'_>,
    chat: &ChatId,
    saved: &SavedSchedule,
    id: &ClientMessageId,
) -> Result<Option<PromptRecord>, StoreError> {
    if let Some(prompt) = saved.queue.iter().find(|prompt| prompt.id == *id) {
        return if prompt.disposition == Disposition::Queued {
            Ok(Some(prompt.clone()))
        } else {
            Err(Refusal::AlreadySent.into())
        };
    }
    match receipt(tx, chat, id)? {
        Some(MessageDelivery::Sent(_)) => Err(Refusal::AlreadySent.into()),
        Some(MessageDelivery::Removed) => Ok(None),
        Some(MessageDelivery::Queued) | None => Err(Refusal::Missing.into()),
    }
}
