use hub_scheduling::{Refusal, origin_of};
use protocol::attachment::Attachment;
use protocol::event::EventBody;
use protocol::model::{AttachmentId, ChatId, ClientMessageId, DeviceId, Seq};
use protocol::prompt::PromptFrom;
use protocol::worker::executions::{Intent, MAX_PROMPT_ID_BYTES};
use rusqlite::{Connection, OptionalExtension, Transaction};

use super::super::attachments::{AddedBy, add_on, required_attachment};
use super::super::chats::capture;
use super::super::events::insert_scheduled;
use super::super::operations::Saved;
use super::super::sent::{note_active, queued_by_the_person};
use super::super::{Fact, OneValue, Store, StoreError, lock, seq_column};
use super::commit::Commit;
use super::logged::receipt;
use super::rows::{append_prompt, archive_undecided, read_schedule, save_changes};
use super::{Schedule, spoken};
use crate::scheduling::{Disposition, Hold, PromptRecord, SavedSchedule, Submission, Timing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submitted {
    /// Its place in the log. A removed prompt retains its ID without entering the log.
    pub at: Option<Seq>,
    /// The hub had it already, so this changed nothing.
    pub again: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MessageDelivery {
    Queued,
    Sent(Seq),
    Removed,
}

impl Store {
    /// A tool retry can arrive after the person removed the message. A receipt alone cannot tell.
    pub(crate) fn message_delivery(&self, chat: &ChatId, id: &ClientMessageId) -> Result<MessageDelivery, StoreError> {
        Ok(receipt(&lock(&self.reader), chat, id)?.unwrap_or(MessageDelivery::Removed))
    }

    /// What came of an earlier submission with this ID, if there was one.
    pub(crate) fn submitted(&self, chat: &ChatId, id: &ClientMessageId) -> Result<Option<Submitted>, StoreError> {
        submitted_on(&lock(&self.reader), chat, id)
    }

    pub(crate) fn submit_prompt(&self, chat: &mut Schedule, submission: &Submission) -> Result<Submitted, StoreError> {
        chat.change(self, |tx, id, now, saved| submit_in(tx, id, now, saved, submission))
    }

    /// A prompt reference names the original `UserPrompt` in this chat, even during a later turn.
    pub(crate) fn prompt_device(&self, chat: &ChatId, prompt: Seq) -> Result<Option<DeviceId>, StoreError> {
        let conn = lock(&self.reader);
        let query = "SELECT p.device FROM events e JOIN scheduled_prompts p
                     ON p.session_id = e.session_id AND p.id = e.client_msg_id AND p.logged = e.seq
                     WHERE e.session_id = ? AND e.seq = ? AND e.kind = 'user_prompt' AND p.device IS NOT NULL";
        let device = conn
            .prepare_cached(query)?
            .query_row(rusqlite::params![chat.as_str(), seq_column(prompt)], OneValue::read::<String>)
            .optional()?;
        Ok(device.map(DeviceId::from))
    }

    /// Another chat's message, with the files its worker sent for it. `follower` then hears how this chat gets on.
    pub(crate) fn receive_message(
        &self,
        chat: &mut Schedule,
        message: &Submission,
        files: &[Attachment],
        follower: Option<&ChatId>,
    ) -> Result<Saved, StoreError> {
        let following = follower.map(|caller| self.chat_workspace(caller)).transpose()?;
        let saved = chat.change(self, |tx, id, now, saved| {
            if submitted_on(tx, id, &message.id)?.is_none() {
                for file in files {
                    add_on(tx, id, file, AddedBy::Client, now)?;
                }
            }
            submit_in(tx, id, now, saved, message)?;
            let message = message.id.clone();
            let receipt = match follower {
                Some(chat) => Saved::FollowedMessage(message, super::super::follows::ensure_on(tx, chat, id, now)?),
                None => Saved::Message(message),
            };
            tx.receipt(receipt.clone());
            Ok::<_, StoreError>(receipt)
        })?;
        if let (Some(caller), Some(workspace)) = (follower, following) {
            self.chat_changed(caller, &workspace, &[Fact::Follows]);
        }
        Ok(saved)
    }
}

/// For a prompt that goes at once to a chat whose own task isn't the one writing. It's logged, which has that task
/// read its schedule again. Wake the task once this commits.
pub(in crate::store) fn submit_on(
    tx: &Transaction<'_>,
    chat: &ChatId,
    now: i64,
    submission: &Submission,
    accompanying: Option<EventBody>,
) -> Result<(), StoreError> {
    debug_assert_eq!(submission.timing, Timing::Now, "only the chat's own task queues a prompt for later");
    let mut saved = read_schedule(tx, chat)?;
    let before = super::Phase::saved(&saved);
    let commit = Commit::new(tx, None);
    let submitted = submit_in(&commit, chat, now, &mut saved, submission)?;
    if !submitted.again
        && let Some(event) = accompanying
    {
        insert_scheduled(&commit, chat, now, None, &event, None)?;
    }
    save_changes(&commit, chat, before, &saved)?;
    Ok(())
}

/// Asking again with the same ID gets the first one's answer, even where a new prompt would be refused.
pub(in crate::store) fn submit_in(
    tx: &Commit<'_>,
    chat: &ChatId,
    now: i64,
    saved: &mut SavedSchedule,
    submission: &Submission,
) -> Result<Submitted, StoreError> {
    if let Some(submitted) = submitted_on(tx, chat, &submission.id)? {
        return Ok(submitted);
    }
    check(tx, chat, saved, submission)?;
    let Submission { id, prompt, from, timing, compaction, device } = submission.clone();
    if compaction.is_some() && saved.will_compact() {
        return Ok(Submitted { at: None, again: true });
    }
    if queued_by_the_person(&from) {
        tx.acted(note_active(tx, chat, now)?);
    }
    if timing == Timing::Now && from.is_person() && !prompt.spoken {
        spoken::typed(tx, chat, saved)?;
    }
    let files = prompt.files.iter().map(|file| carried(tx, chat, file)).collect::<Result<_, _>>()?;
    let mut record = PromptRecord {
        id,
        revision: 0,
        prompt: prompt.with_files(files),
        origin: origin_of(&from),
        device,
        from,
        compaction,
        intent: Intent::SeparateTurn,
        disposition: Disposition::Queued,
        logged: None,
    };
    capture(tx, chat, &mut record.prompt)?;
    // A compaction would end up behind the work under way, so it waits where the person can still change it.
    if timing == Timing::Now && (record.compaction.is_none() || !saved.at_work()) {
        send(tx, chat, now, saved, &mut record)?;
    }
    append_prompt(tx, chat, &record)?;
    tx.changed(if record.disposition == Disposition::Queued { Fact::Queue } else { Fact::Work });
    let at = record.logged;
    saved.queue.push(record);
    Ok(Submitted { at, again: false })
}

fn check(
    tx: &Transaction<'_>,
    chat: &ChatId,
    saved: &SavedSchedule,
    submission: &Submission,
) -> Result<(), StoreError> {
    let Submission { id, prompt, from, compaction, device, .. } = submission;
    if id.as_str().len() > MAX_PROMPT_ID_BYTES {
        return Err(Refusal::IdTooLong.into());
    }
    if !prompt.says_or_carries() {
        return Err(Refusal::Empty.into());
    }
    admit(tx, chat, saved, from)?;
    if from.is_person() && prompt.spoken {
        saved.in_conversation_on(device.as_ref())?;
    }
    if compaction.is_some() && !saved.conversation.opened {
        return Err(Refusal::NothingToCompact.into());
    }
    Ok(())
}

/// Checked under the same lock as the write, since the chat may have closed or its workspace begun archiving since the
/// caller looked it up. News of a follow happens only once, so it's kept while an archive can still be called off.
pub(super) fn admit(
    tx: &Transaction<'_>,
    chat: &ChatId,
    saved: &SavedSchedule,
    from: &PromptFrom,
) -> Result<(), StoreError> {
    match saved.hold {
        None | Some(Hold::SetupRunning) => Ok(()),
        Some(Hold::WorkspaceUnavailable)
            if matches!(from, PromptFrom::Follow { .. }) && archive_undecided(tx, chat)? =>
        {
            Ok(())
        }
        Some(Hold::ChatClosed) => Err(Refusal::ChatClosed.into()),
        Some(Hold::WorkspaceUnavailable | Hold::EndingForArchive | Hold::Unknown) => {
            Err(Refusal::WorkspaceNotOpen.into())
        }
    }
}

/// A draft can let go of a file up to the moment the prompt claims it.
fn carried(tx: &Transaction<'_>, chat: &ChatId, file: &AttachmentId) -> Result<Attachment, StoreError> {
    required_attachment(tx, chat, file)
        .map_err(|error| if matches!(error, StoreError::NotFound { .. }) { Refusal::MissingFile.into() } else { error })
}

/// Has a prompt go as soon as it can, which a failed or stopped chat goes on for. The caller writes the prompt.
pub(super) fn send(
    tx: &Commit<'_>,
    chat: &ChatId,
    now: i64,
    saved: &mut SavedSchedule,
    prompt: &mut PromptRecord,
) -> Result<(), StoreError> {
    saved.control = saved.resume_for(prompt)?;
    if prompt.compaction.is_none() {
        prompt.intent = Intent::Immediate;
    }
    log_prompt(tx, chat, now, saved, prompt)
}

/// It's the agent's from now on, and can't be edited.
pub(super) fn log_prompt(
    tx: &Commit<'_>,
    chat: &ChatId,
    now: i64,
    saved: &SavedSchedule,
    prompt: &mut PromptRecord,
) -> Result<(), StoreError> {
    // One said out loud and queued can go once the conversation is over.
    prompt.prompt.spoken &= !saved.interaction.is_typing();
    let client_msg_id = Some(prompt.id.clone());
    let body = match &prompt.compaction {
        Some(compaction) => EventBody::CompactionAsked { client_msg_id, keeping: compaction.keeping.clone() },
        None => EventBody::UserPrompt { client_msg_id, prompt: prompt.prompt.clone(), from: prompt.from.clone() },
    };
    prompt.disposition = Disposition::Pending;
    prompt.logged = Some(insert_scheduled(tx, chat, now, None, &body, Some(&prompt.id))?);
    Ok(())
}

fn submitted_on(conn: &Connection, chat: &ChatId, id: &ClientMessageId) -> Result<Option<Submitted>, StoreError> {
    Ok(receipt(conn, chat, id)?.map(|delivery| {
        let at = match delivery {
            MessageDelivery::Sent(seq) => Some(seq),
            MessageDelivery::Queued | MessageDelivery::Removed => None,
        };
        Submitted { at, again: true }
    }))
}
