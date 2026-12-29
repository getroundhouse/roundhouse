use hub_scheduling::{Refusal, origin_of};
use protocol::attachment::Attachment;
use protocol::event::EventBody;
use protocol::model::{AttachmentId, ClientMessageId, Seq, SessionId};
use protocol::prompt::PromptFrom;
use protocol::worker::sessions::{Intent, MAX_PROMPT_ID_BYTES};
use rusqlite::{Connection, Transaction};

use super::super::attachments::{AddedBy, add_on, required_attachment};
use super::super::events::insert_scheduled;
use super::super::operations::Saved;
use super::super::queue::sent_at;
use super::super::sent::{note_active, queued_by_the_person};
use super::super::sessions::capture;
use super::super::{Store, StoreError, lock};
use super::commit::Commit;
use super::rows::{append_prompt, archive_undecided, read_prompt, read_session};
use super::schedule::save_on;
use super::{Schedule, spoken};
use crate::scheduling::{Disposition, Hold, PromptRecord, SavedSession, Submission, Timing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submitted {
    /// Its place in the log. `None` while it's queued.
    pub at: Option<Seq>,
    /// The hub had it already, so this changed nothing.
    pub again: bool,
}

impl Store {
    /// What came of an earlier submission with this ID, if there was one.
    pub(crate) fn submitted(&self, chat: &SessionId, id: &ClientMessageId) -> Result<Option<Submitted>, StoreError> {
        submitted_on(&lock(&self.reader), chat, id)
    }

    pub(crate) fn submit_prompt(&self, chat: &mut Schedule, submission: &Submission) -> Result<Submitted, StoreError> {
        let sent = chat.change(self, |tx, id, now, saved| submit_in(tx, id, now, saved, submission))?;
        if !sent.again
            && let Some(device) = &submission.device
        {
            chat.devices.insert(submission.id.clone(), device.clone());
        }
        Ok(sent)
    }

    /// Another chat's message, with the files its worker sent for it. `follower` then hears how this chat gets on.
    pub(crate) fn receive_message(
        &self,
        chat: &mut Schedule,
        message: &Submission,
        files: &[Attachment],
        follower: Option<&SessionId>,
    ) -> Result<Saved, StoreError> {
        chat.change(self, |tx, id, now, saved| {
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
            Ok(receipt)
        })
    }
}

/// For a prompt that goes at once to a chat whose own task isn't the one writing. It's logged, which has that task
/// read its schedule again. Wake the task once this commits.
pub(in crate::store) fn submit_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    now: i64,
    submission: &Submission,
    accompanying: Option<EventBody>,
) -> Result<(), StoreError> {
    debug_assert_eq!(submission.timing, Timing::Now, "only the chat's own task queues a prompt for later");
    let mut saved = read_session(tx, chat)?;
    let commit = Commit::new(tx, None);
    let submitted = submit_in(&commit, chat, now, &mut saved, submission)?;
    if !submitted.again
        && let Some(event) = accompanying
    {
        insert_scheduled(&commit, chat, now, None, &event, None)?;
    }
    save_on(tx, chat, &saved)
}

/// Asking again with the same ID gets the first one's answer, even where a new prompt would be refused.
pub(in crate::store) fn submit_in(
    tx: &Commit<'_>,
    chat: &SessionId,
    now: i64,
    saved: &mut SavedSession,
    submission: &Submission,
) -> Result<Submitted, StoreError> {
    if let Some(submitted) = submitted_on(tx, chat, &submission.id)? {
        return Ok(submitted);
    }
    check(tx, chat, saved, submission)?;
    let Submission { id, prompt, from, timing, compaction, device: _ } = submission.clone();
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
        prompt: prompt.with_files(files),
        origin: origin_of(&from),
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
    let at = record.logged;
    saved.queue.push(record);
    Ok(Submitted { at, again: false })
}

fn check(
    tx: &Transaction<'_>,
    chat: &SessionId,
    saved: &SavedSession,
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
    chat: &SessionId,
    saved: &SavedSession,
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
fn carried(tx: &Transaction<'_>, chat: &SessionId, file: &AttachmentId) -> Result<Attachment, StoreError> {
    required_attachment(tx, chat, file)
        .map_err(|error| if matches!(error, StoreError::NotFound { .. }) { Refusal::MissingFile.into() } else { error })
}

/// Has a prompt go as soon as it can, which a failed or stopped chat goes on for. The caller writes the prompt.
pub(super) fn send(
    tx: &Commit<'_>,
    chat: &SessionId,
    now: i64,
    saved: &mut SavedSession,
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
    chat: &SessionId,
    now: i64,
    saved: &SavedSession,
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

fn submitted_on(conn: &Connection, chat: &SessionId, id: &ClientMessageId) -> Result<Option<Submitted>, StoreError> {
    if let Some(prompt) = read_prompt(conn, chat, id)? {
        return Ok(Some(Submitted { at: prompt.logged, again: true }));
    }
    // Only the log has one sent before the hub kept schedules.
    Ok(sent_at(conn, chat, id)?.map(|at| Submitted { at: Some(at), again: true }))
}
