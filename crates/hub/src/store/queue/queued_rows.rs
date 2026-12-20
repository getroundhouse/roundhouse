use protocol::model::{
    Account, ClientMessageId, Proposal, QueuedCompaction, QueuedPrompt, Seq, SessionId, WorkspaceStatus,
};
use protocol::prompt::PromptFrom;
use rusqlite::{Connection, OptionalExtension, params};

use super::super::follows::Judged;
use super::super::proposals::take_back_answer_on;
use super::super::sent::queued_by_the_person;
use super::super::sessions::session_on;
use super::super::starts::{let_go_of_taken_out_on, prompt_removed_on};
use super::super::{OneValue, Reading, Saved, Store, StoreError, lock, required_json_at, seq_of};

pub enum Queued {
    Done(Box<Queuing>),
    /// A prompt with its ID has been recorded, so it's been sent and can't change.
    AlreadySent,
}

impl Queued {
    pub fn queuing(self) -> Option<Queuing> {
        match self {
            Queued::Done(queuing) => Some(*queuing),
            Queued::AlreadySent => None,
        }
    }
}

pub struct Unqueued {
    pub reading: Reading,
    /// When the prompt was the one telling the agent of it.
    pub taken_back: Option<Proposal>,
    /// What the follow of a start told, when the prompt was the one the start was to send.
    pub told: Judged,
}

pub struct Queuing {
    pub reading: Reading,
    /// Whether queuing it moved when the person was last active, as queuing their own prompt does.
    pub noted_active: bool,
    /// When queuing it changed when the account was last used.
    pub account: Option<Account>,
}

pub enum Changed {
    Done(Box<Reading>),
    /// It's been recorded, so the agent has it as it was.
    AlreadySent,
    NotQueued,
    /// The change would leave it saying nothing and carrying nothing.
    WouldBeEmpty,
    /// The hub wrote it, such as to tell the agent the answer to a proposal, so its words are the hub's to say.
    NotWritten,
}

/// Recheck under the same lock as the write. The chat may have closed or its workspace begun archiving
/// since the tool looked up the chat.
pub(in crate::store) fn check_prompt_target(conn: &Connection, id: &SessionId) -> Result<(), StoreError> {
    let ready = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM chats s JOIN workspaces w ON s.workspace_id = w.id
          WHERE s.id = ? AND s.closed_at_ms IS NULL AND w.status = ?)",
        params![id.as_str(), super::super::text_of(&WorkspaceStatus::Ready)],
        OneValue::read::<bool>,
    )?;
    if ready {
        Ok(())
    } else {
        Err(StoreError::NotFound { kind: "open chat in a ready workspace", id: id.to_string() })
    }
}

impl Store {
    /// Where the prompt with `client_msg_id` was recorded, if it was, so a request sent again can be told what the
    /// first one did.
    pub fn sent_at(&self, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<Option<Seq>, StoreError> {
        sent_at(&lock(&self.reader), id, client_msg_id)
    }

    /// Whether the prompt with `client_msg_id` is queued or was sent, so queuing it again is a retry.
    pub fn queued_or_sent(&self, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<bool, StoreError> {
        let conn = lock(&self.reader);
        let queued = read_queue(&conn, id)?.iter().any(|queued| queued.client_msg_id == *client_msg_id);
        Ok(queued || was_sent(&conn, id, client_msg_id)?)
    }

    /// If a prompt with its ID is queued already, this is a retry, and changes nothing. One that's been recorded is
    /// refused, so a retry that comes after it was sent doesn't queue it again.
    pub fn queue_prompt(&self, id: &SessionId, prompt: &QueuedPrompt) -> Result<Queued, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        check_prompt_target(&tx, id)?;
        let queued = queue_on(&tx, id, prompt, self.clock.now_ms())?;
        if matches!(queued, Queued::Done(_)) {
            self.commit_rpc(tx, || Saved::Queued(id.clone()))?;
        }
        Ok(queued)
    }

    /// An agent's message, its files and its receipt must survive a restart together. Recheck that the
    /// chat can still take a message after fetching the files from the sending worker.
    pub(crate) fn queue_message(
        &self,
        id: &SessionId,
        prompt: &QueuedPrompt,
        follower: Option<&SessionId>,
    ) -> Result<(Saved, Option<Queuing>), StoreError> {
        use super::super::attachments::{AddedBy, add_on};

        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        check_prompt_target(&tx, id)?;
        let now = self.clock.now_ms();
        for file in &prompt.prompt.files {
            add_on(&tx, id, file, AddedBy::Client, now)?;
        }
        let queued = queue_on(&tx, id, prompt, now)?.queuing();
        let message = prompt.client_msg_id.clone();
        let saved = match follower {
            Some(caller) => Saved::FollowedMessage(message, super::super::follows::ensure_on(&tx, caller, id, now)?),
            None => Saved::Message(message),
        };
        self.commit_rpc(tx, || saved.clone())?;
        Ok((saved, queued))
    }

    /// Queues `prompt` unless a compaction is queued already.
    pub fn queue_unless_compacting(&self, id: &SessionId, prompt: &QueuedPrompt) -> Result<Queued, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        check_prompt_target(&tx, id)?;
        let queued = if read_queue(&tx, id)?.iter().any(|queued| queued.compaction.is_some()) {
            let session = session_on(&tx, id)?;
            let reading = Reading { session, changed: false };
            Queued::Done(Box::new(Queuing { reading, noted_active: false, account: None }))
        } else {
            queue_on(&tx, id, prompt, self.clock.now_ms())?
        };
        if matches!(queued, Queued::Done(_)) {
            self.commit_rpc(tx, || Saved::Queued(id.clone()))?;
        }
        Ok(queued)
    }

    /// It keeps its place and its files, and whether it's a compaction is as `read` says of its new text. One that's
    /// been sent or taken out is refused, so a late change isn't kept as if it would be sent, and so is one the hub
    /// wrote, whatever a client offers.
    pub fn change_queued(
        &self,
        id: &SessionId,
        client_msg_id: &ClientMessageId,
        text: &str,
        editor: PromptFrom,
        read: impl FnOnce(&QueuedPrompt) -> Option<QueuedCompaction>,
    ) -> Result<Changed, StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        if matches!(editor, PromptFrom::Session { .. }) {
            check_prompt_target(&conn, id)?;
        }
        if was_sent(&conn, id, client_msg_id)? {
            return Ok(Changed::AlreadySent);
        }
        let mut queue = read_queue(&conn, id)?;
        let Some(queued) = queue.iter_mut().find(|queued| queued.client_msg_id == *client_msg_id) else {
            return Ok(Changed::NotQueued);
        };
        if !queued.from.is_written() {
            return Ok(Changed::NotWritten);
        }
        if queued.prompt.text != text {
            text.clone_into(&mut queued.prompt.text);
            if !queued.prompt.says_or_carries() {
                return Ok(Changed::WouldBeEmpty);
            }
            queued.intent = Some(queued.intent());
            queued.from = editor;
            queued.compaction = read(queued);
        }
        let result = Changed::Done(Box::new(rewrite_queue(&conn, id, &queue)?));
        self.commit_rpc(conn, || Saved::Session(id.clone()))?;
        Ok(result)
    }

    /// One telling the agent the answer to a proposal takes the answer back with it, in the same commit, so no answer
    /// is kept that its agent won't be told of. One a start was to send ends the follow of the start, and lets go of
    /// its files, which nothing else names.
    pub fn unqueue_prompt(&self, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<Unqueued, StoreError> {
        self.remove_queued(id, client_msg_id, false)
    }

    pub(crate) fn remove_queued(
        &self,
        id: &SessionId,
        client_msg_id: &ClientMessageId,
        by_agent: bool,
    ) -> Result<Unqueued, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if by_agent {
            check_prompt_target(&tx, id)?;
        }
        let mut queue = read_queue(&tx, id)?;
        let taken = queue.iter().position(|queued| queued.client_msg_id == *client_msg_id).map(|at| queue.remove(at));
        if by_agent && taken.is_none() {
            return Err(StoreError::NotFound { kind: "queued prompt", id: client_msg_id.to_string() });
        }
        let mut told = match &taken {
            Some(_) => prompt_removed_on(&tx, id, client_msg_id.as_str(), self.clock.now_ms())?,
            None => Judged::default(),
        };
        let taken_back = match taken.as_ref().map(|taken| &taken.from) {
            Some(PromptFrom::ProposalResponse { proposal, revision, .. }) => {
                Some(take_back_answer_on(&tx, proposal, *revision)?)
            }
            _ => None,
        };
        let reading = rewrite_queue(&tx, id, &queue)?;
        if let Some(taken) = &taken {
            told.files.extend(let_go_of_taken_out_on(&tx, id, taken)?);
        }
        self.commit_rpc(tx, || Saved::Session(id.clone()))?;
        Ok(Unqueued { reading, taken_back, told })
    }

    pub fn queue(&self, id: &SessionId) -> Result<Vec<QueuedPrompt>, StoreError> {
        read_queue(&lock(&self.reader), id)
    }

    pub fn first_queued(&self, id: &SessionId) -> Result<Option<QueuedPrompt>, StoreError> {
        Ok(read_queue(&lock(&self.reader), id)?.into_iter().next())
    }

    pub fn queued_prompt(
        &self,
        id: &SessionId,
        client_msg_id: &ClientMessageId,
    ) -> Result<Option<QueuedPrompt>, StoreError> {
        let queue = read_queue(&lock(&self.reader), id)?;
        Ok(queue.into_iter().find(|queued| queued.client_msg_id == *client_msg_id))
    }

    pub fn sessions_with_queues(&self) -> Result<Vec<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare("SELECT id FROM chats WHERE queued <> '[]'")?;
        let ids = statement.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(SessionId::from)).collect::<rusqlite::Result<_>>()?)
    }
}

/// Takes the prompt `client_msg_id` out of the queue, on `conn`, and returns it if it was there: in the transaction
/// that records it, or in the one that ends a start's follow before its prompt is sent.
pub(in super::super) fn take_out_on(
    conn: &Connection,
    id: &SessionId,
    client_msg_id: &ClientMessageId,
) -> Result<Option<QueuedPrompt>, StoreError> {
    let mut queue = read_queue(conn, id)?;
    let Some(at) = queue.iter().position(|queued| queued.client_msg_id == *client_msg_id) else { return Ok(None) };
    let taken = queue.remove(at);
    conn.execute("UPDATE chats SET queued = ? WHERE id = ?", params![serde_json::to_string(&queue)?, id.as_str()])?;
    Ok(Some(taken))
}

/// Queues `prompt` on `conn`, so what else is written with it is kept with it, or not at all.
pub(in super::super) fn queue_on(
    conn: &Connection,
    id: &SessionId,
    prompt: &QueuedPrompt,
    at_ms: i64,
) -> Result<Queued, StoreError> {
    let Some(changed) = push_on(conn, id, prompt)? else { return Ok(Queued::AlreadySent) };
    // Queuing the person's prompt is when they sent it, rather than when the hub does.
    let noted_active = changed && queued_by_the_person(&prompt.from);
    let account = if noted_active { super::super::sent::note_active(conn, id, at_ms)? } else { None };
    let session = session_on(conn, id)?;
    Ok(Queued::Done(Box::new(Queuing { reading: Reading { session, changed }, noted_active, account })))
}

/// Puts `prompt` last in the queue, on `conn`, unless it's there already, and says whether that changed the queue.
/// `None` if it was sent already.
pub(in super::super) fn push_on(
    conn: &Connection,
    id: &SessionId,
    prompt: &QueuedPrompt,
) -> Result<Option<bool>, StoreError> {
    if was_sent(conn, id, &prompt.client_msg_id)? {
        return Ok(None);
    }
    let mut queue = read_queue(conn, id)?;
    if !queue.iter().any(|queued| queued.client_msg_id == prompt.client_msg_id) {
        super::super::archive_after_turn::cancel_for_prompt(conn, id)?;
        let mut next = prompt.clone();
        super::super::sessions::capture(conn, id, &mut next.prompt)?;
        queue.push(next);
    }
    Ok(Some(write_queue(conn, id, &queue)?))
}

/// Whether it's been recorded, which takes it out of the queue in the same commit.
fn was_sent(conn: &Connection, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<bool, StoreError> {
    Ok(sent_at(conn, id, client_msg_id)?.is_some())
}

fn sent_at(conn: &Connection, id: &SessionId, client_msg_id: &ClientMessageId) -> Result<Option<Seq>, StoreError> {
    let sent = conn
        .query_row(
            "SELECT seq FROM events WHERE session_id = ? AND client_msg_id = ?",
            params![id.as_str(), client_msg_id.as_str()],
            |row| seq_of(row, OneValue),
        )
        .optional()?;
    Ok(sent)
}

pub(in super::super) fn read_queue(conn: &Connection, id: &SessionId) -> Result<Vec<QueuedPrompt>, StoreError> {
    let queue = conn
        .query_row("SELECT queued FROM chats WHERE id = ?", [id.as_str()], |row| required_json_at(row, OneValue))
        .optional()?;
    queue.ok_or_else(|| StoreError::NotFound { kind: "session", id: id.to_string() })
}

/// Writes the session's queue only if it changed, so the revision moves only then, and says whether it did.
fn write_queue(conn: &Connection, id: &SessionId, queue: &[QueuedPrompt]) -> Result<bool, StoreError> {
    let json = serde_json::to_string(queue)?;
    Ok(conn.execute("UPDATE chats SET queued = ?1 WHERE id = ?2 AND queued <> ?1", params![json, id.as_str()])? > 0)
}

fn rewrite_queue(conn: &Connection, id: &SessionId, queue: &[QueuedPrompt]) -> Result<Reading, StoreError> {
    let changed = write_queue(conn, id, queue)?;
    Ok(Reading { session: session_on(conn, id)?, changed })
}
