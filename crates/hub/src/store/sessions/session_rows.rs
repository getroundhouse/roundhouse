use protocol::attachment::Attachment;
use protocol::capability::approvals::ApprovalMode;
use protocol::model::{
    AccountId, AccountSource, AgentKind, ClientRequestId, Draft, Follow, Interaction, QueuedPrompt, Seq, Session,
    SessionId, Title, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::super::made::{Made, made_by};
use super::super::started_by::{started_by_at, started_by_column};
use super::super::workspaces::workspace_on;
use super::super::{
    ByColumn, Columns, Saved, Store, StoreError, StoredSession, columns, json_at, lock, maybe_text_at,
    required_json_at, rev_of, seq_column, seq_of, text_at, text_of,
};
use crate::scheduling::Submission;

#[derive(Clone, Copy)]
enum Creation<'a> {
    Requested(Option<&'a ClientRequestId>),
    Ensure,
}

columns! {
    /// Follows and execution share the chat's revision.
    struct ChatColumns {
        id, workspace_id, status, last_seq, created_at_ms, updated_at_ms, title, closed_at_ms, reply_seq, read_seq,
        background_tasks, title_source, queued, queue_held, turn_started_at_ms, user_active_at_ms, draft,
        decision_draft, untaken, open_approvals, reply_outcome, conversation, started_by, composer,
        retry_seq,
    } then {
        follows = "(SELECT json_group_array(json_object('id', id, 'session_id', session_id, 'workspace_id', workspace_id,
            'number', number, 'call', call, 'until', until, 'started_at_ms', started_at_ms, 'watching', json(watch),
            'told_by', told_by, 'kind', kind, CASE kind WHEN 'chat' THEN 'session' ELSE 'workspace' END, followed))
            FROM (SELECT * FROM follows WHERE follows.session_id = chats.id AND ended_at_ms IS NULL
                ORDER BY started_at_ms, id))",
        rev,
    }
    written as ChatValues with { client_request_id }, updatable
}

columns! {
    struct ExecutionColumns {
        agent, agent_session_id, agent_opened, model, mode, effort, speed, account_id, account_source, placed_automatically,
        needs_an_account, agent_capabilities,
    }
    written as ExecutionValues with { chat_id }, updatable
}

/// Read both rows in one statement so a handoff can never show up halfway through a chat read.
pub(in super::super) fn select_chat(suffix: &str) -> String {
    format!(
        "SELECT {}, {} FROM chats JOIN chat_execution ON chat_execution.chat_id = chats.id {suffix}",
        ChatColumns::LIST,
        ExecutionColumns::LIST,
    )
}

/// NULL when nothing is typed.
pub(in super::super) fn draft_column(draft: &Draft) -> serde_json::Result<Option<String>> {
    (!draft.is_empty()).then(|| serde_json::to_string(draft)).transpose()
}

pub(in super::super) fn session_from_row(row: &Row) -> rusqlite::Result<StoredSession> {
    let c = ChatColumns::at(0);
    let execution = ExecutionColumns::at(ChatColumns::COUNT);
    // Written by the query, from the follows table, so one it can't read is a query that doesn't match `Follow`.
    let follows: Vec<Follow> = required_json_at(row, c.follows)?;
    Ok(StoredSession {
        session: Session {
            composer: row
                .at::<Option<String>>(c.composer)?
                .map(|json| super::super::json_from(c.composer, &json))
                .transpose()?,
            id: row.at::<String>(c.id)?.into(),
            workspace_id: row.at::<String>(c.workspace_id)?.into(),
            agent: text_at::<AgentKind>(row, execution.agent)?,
            model: text_at(row, execution.model)?,
            mode: required_json_at::<ApprovalMode>(row, execution.mode)?,
            status: text_at(row, c.status)?,
            last_seq: seq_of(row, c.last_seq)?,
            created_at_ms: row.at(c.created_at_ms)?,
            started_by: started_by_at(row, c.started_by)?,
            updated_at_ms: row.at(c.updated_at_ms)?,
            title: row.at::<Option<String>>(c.title)?.map(Title::stored),
            closed_at_ms: row.at(c.closed_at_ms)?,
            reply_seq: seq_of(row, c.reply_seq)?,
            retry: row.at::<Option<i64>>(c.retry_seq)?.map(|seq| Seq::new(seq.cast_unsigned())),
            // An outcome this build doesn't know is `Unknown`, as any is.
            reply_outcome: maybe_text_at(row, c.reply_outcome)?,
            read_seq: seq_of(row, c.read_seq)?,
            // Written only by this hub, as JSON. Anything it can't read is nothing it knows to be running.
            background_tasks: json_at(row, c.background_tasks)?.unwrap_or_default(),
            title_source: text_at(row, c.title_source)?,
            queued: required_json_at::<Vec<QueuedPrompt>>(row, c.queued)?,
            queue_held: row.at(c.queue_held)?,
            placed_automatically: row.at(execution.placed_automatically)?,
            needs_an_account: row.at(execution.needs_an_account)?,
            // The device that has the conversation, written only by this hub, as JSON, while the mode is on. One it
            // can't read is as good as the mode being off.
            interaction: json_at(row, c.conversation)?
                .map_or(Interaction::Typing, |device| Interaction::Conversation { device }),
            turn_started_at_ms: row.at(c.turn_started_at_ms)?,
            effort: text_at(row, execution.effort)?,
            speed: text_at(row, execution.speed)?,
            account: row.at::<Option<String>>(execution.account_id)?.map(AccountId::from),
            account_source: maybe_text_at::<AccountSource>(row, execution.account_source)?,
            user_active_at_ms: row.at(c.user_active_at_ms)?,
            // Written only by this hub, as JSON. One it can't read is as good as nothing typed.
            draft: json_at(row, c.draft)?.unwrap_or_default(),
            // The same.
            decision_draft: json_at(row, c.decision_draft)?,
            // Written only by this hub, as JSON. One it can't read says nothing, which leaves whether a compaction
            // waits to the hub.
            untaken: json_at(row, c.untaken)?,
            // Written only by this hub, as JSON, which a chat can't do without, so one it can't read fails the row, as
            // the queue does.
            open_approvals: required_json_at(row, c.open_approvals)?,
            agent_opened: Some(row.at(execution.agent_opened)?),
            agent_capabilities: json_at(row, execution.agent_capabilities)?,
            follows,
            rev: rev_of(row, c.rev)?,
        },
        agent_session_id: row.at::<Option<String>>(execution.agent_session_id)?.map(Into::into),
    })
}

fn with_session_values<R>(
    stored: &StoredSession,
    client_request_id: Option<&ClientRequestId>,
    write: impl FnOnce(ChatValues<'_>, ExecutionValues<'_>) -> Result<R, StoreError>,
) -> Result<R, StoreError> {
    let session = &stored.session;
    let chat = ChatValues {
        id: &session.id.as_str(),
        workspace_id: &session.workspace_id.as_str(),
        status: &text_of(&session.status),
        last_seq: &seq_column(session.last_seq),
        created_at_ms: &session.created_at_ms,
        updated_at_ms: &session.updated_at_ms,
        title: &session.title.as_deref(),
        closed_at_ms: &session.closed_at_ms,
        reply_seq: &seq_column(session.reply_seq),
        retry_seq: &session.retry.map(seq_column),
        read_seq: &seq_column(session.read_seq),
        background_tasks: &serde_json::to_string(&session.background_tasks)?,
        title_source: &text_of(&session.title_source),
        queued: &serde_json::to_string(&session.queued)?,
        queue_held: &session.queue_held,
        turn_started_at_ms: &session.turn_started_at_ms,
        user_active_at_ms: &session.user_active_at_ms,
        draft: &draft_column(&session.draft)?,
        decision_draft: &session.decision_draft.as_ref().map(serde_json::to_string).transpose()?,
        untaken: &serde_json::to_string(session.untaken.as_deref().unwrap_or_default())?,
        open_approvals: &serde_json::to_string(&session.open_approvals)?,
        reply_outcome: &session.reply_outcome.as_ref().map(text_of),
        conversation: &session.interaction.device().map(serde_json::to_string).transpose()?,
        composer: &session.composer.as_ref().map(serde_json::to_string).transpose()?,
        started_by: &started_by_column(&session.started_by)?,
        client_request_id: &client_request_id.map(ClientRequestId::as_str),
    };
    let execution = ExecutionValues {
        chat_id: &session.id.as_str(),
        agent: &text_of(&session.agent),
        agent_session_id: &stored.agent_session_id.as_ref().map(protocol::model::AgentSessionId::as_str),
        agent_opened: &(session.agent_opened == Some(true)),
        model: &session.model.as_str(),
        mode: &serde_json::to_string(&session.mode)?,
        effort: &text_of(&session.effort),
        speed: &text_of(&session.speed),
        account_id: &session.account.as_ref().map(AccountId::as_str),
        account_source: &session.account_source.as_ref().map(text_of),
        placed_automatically: &session.placed_automatically,
        needs_an_account: &session.needs_an_account,
        agent_capabilities: &session.agent_capabilities.as_ref().map(serde_json::to_string).transpose()?,
    };
    write(chat, execution)
}

pub(in super::super) fn session_on(conn: &Connection, id: &SessionId) -> Result<StoredSession, StoreError> {
    conn.query_row(&select_chat("WHERE id = ?"), [id.as_str()], session_from_row)
        .optional()?
        .ok_or_else(|| StoreError::NotFound { kind: "session", id: id.to_string() })
}

pub(in crate::store) fn sessions_on(conn: &Connection, workspace_id: &WorkspaceId) -> Result<Vec<Session>, StoreError> {
    let mut statement = conn.prepare_cached(&select_chat("WHERE workspace_id = ? ORDER BY created_at_ms, id"))?;
    let rows = statement.query_map([workspace_id.as_str()], session_from_row)?;
    let sessions = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(sessions.into_iter().map(|s| s.session).collect())
}

/// Read newest first so the writer can stop at the first match, without loading closed chats.
fn open_session_on(
    conn: &Connection,
    workspace: &WorkspaceId,
    accepts: fn(&Session) -> bool,
) -> Result<Option<Session>, StoreError> {
    let query = select_chat("WHERE workspace_id = ? AND closed_at_ms IS NULL ORDER BY created_at_ms DESC, id DESC");
    let mut statement = conn.prepare_cached(&query)?;
    let mut rows = statement.query([workspace.as_str()])?;
    while let Some(row) = rows.next()? {
        let chat = session_from_row(row)?.session;
        if accepts(&chat) {
            return Ok(Some(chat));
        }
    }
    Ok(None)
}

fn insert_on(
    tx: &Transaction<'_>,
    stored: &StoredSession,
    client_request_id: Option<&ClientRequestId>,
) -> Result<(), StoreError> {
    with_session_values(stored, client_request_id, |chat, execution| {
        tx.execute(&format!("INSERT INTO chats {}", ChatValues::INSERT), chat.params())?;
        tx.execute(&format!("INSERT INTO chat_execution {}", ExecutionValues::INSERT), execution.params())?;
        Ok(())
    })
}

/// Replaces both rows of an existing chat, letting SQLite triggers assign the new revision.
#[cfg(any(test, feature = "testing"))]
pub(in super::super) fn rewrite_on(tx: &Transaction<'_>, session: &Session) -> Result<(), StoreError> {
    let existing = session_on(tx, &session.id)?;
    let mut stored = StoredSession { session: session.clone(), agent_session_id: existing.agent_session_id };
    stored.session.agent_opened = session.agent_opened.or(existing.session.agent_opened);
    with_session_values(&stored, None, |chat, execution| {
        let id = session.id.as_str();
        tx.execute(&format!("UPDATE chats SET {} WHERE id = ?", ChatValues::UPDATE_SET), chat.update_params(&id))?;
        tx.execute(
            &format!("UPDATE chat_execution SET {} WHERE chat_id = ?", ExecutionValues::UPDATE_SET),
            execution.update_params(&id),
        )?;
        Ok(())
    })
}

impl Store {
    /// Keep the chat, its first prompt, the files it names and the retry receipt together. An agent starting a chat
    /// leaves the time the person last worked in the workspace alone. Return None if archiving won the race.
    pub(crate) fn insert_agent_chat(
        &self,
        stored: &StoredSession,
        prompt: &Submission,
        files: &[Attachment],
        follower: Option<&SessionId>,
    ) -> Result<Option<(Session, Saved)>, StoreError> {
        use super::super::attachments::{AddedBy, add_on};
        use super::super::scheduling::submit_on;
        use super::super::titles::decisions::supplied;

        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let chat = &stored.session;
        if workspace_on(&tx, &chat.workspace_id)?.status != protocol::model::WorkspaceStatus::Ready {
            return Ok(None);
        }
        insert_on(&tx, stored, None)?;
        for file in files {
            add_on(&tx, &chat.id, file, AddedBy::Client, chat.created_at_ms)?;
        }
        let title = chat.title.clone().map(|title| supplied(chat.agent, title, false));
        submit_on(&tx, &chat.id, self.clock.now_ms(), prompt, title)?;
        let made = session_on(&tx, &chat.id)?;
        let saved = match follower {
            Some(caller) => Saved::FollowedChat(
                chat.id.clone(),
                super::super::follows::ensure_on(&tx, caller, &chat.id, self.clock.now_ms())?,
            ),
            None => Saved::Session(chat.id.clone()),
        };
        self.commit_rpc(tx, || saved.clone())?;
        Ok(Some((made.session, saved)))
    }

    /// Returns the session as stored, with its revision. Making it moves when the person last did something in its
    /// workspace, in the same commit.
    pub fn insert_session(
        &self,
        stored: &StoredSession,
        client_request_id: Option<&ClientRequestId>,
    ) -> Result<Made<StoredSession>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(made) = made_by(&tx, client_request_id)? {
            return Ok(Made::Earlier(made));
        }
        self.make_session(tx, stored, Creation::Requested(client_request_id)).map(Made::New)
    }

    pub(crate) fn open_session(
        &self,
        workspace: &WorkspaceId,
        accepts: fn(&Session) -> bool,
    ) -> Result<Option<Session>, StoreError> {
        open_session_on(&lock(&self.reader), workspace, accepts)
    }

    /// A client and a workspace start can both ask for the first chat. Check again on the writer so the
    /// second request sees the first chat even if both worked out its settings at the same time.
    pub(crate) fn ensure_session(
        &self,
        stored: &StoredSession,
        accepts: fn(&Session) -> bool,
    ) -> Result<Option<Made<Session>>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let workspace = &stored.session.workspace_id;
        if let Some(chat) = open_session_on(&tx, workspace, accepts)? {
            return Ok(Some(Made::Earlier(chat)));
        }
        if workspace_on(&tx, workspace)?.status != protocol::model::WorkspaceStatus::Ready {
            return Ok(None);
        }
        let made = self.make_session(tx, stored, Creation::Ensure)?;
        Ok(Some(Made::New(made.session)))
    }

    fn make_session(
        &self,
        tx: Transaction<'_>,
        stored: &StoredSession,
        creation: Creation<'_>,
    ) -> Result<StoredSession, StoreError> {
        let session = &stored.session;
        let (request, explicit) = match creation {
            Creation::Requested(id) => (id, true),
            Creation::Ensure => (None, false),
        };
        insert_on(&tx, stored, request)?;
        // A client can open the first chat on behalf of an agent's workspace start.
        tx.execute(
            "UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = ?2 AND (start IS NULL OR ?3)",
            params![session.created_at_ms, session.workspace_id.as_str(), explicit],
        )?;
        let made = session_on(&tx, &session.id)?;
        self.commit_rpc(tx, || Saved::Session(session.id.clone()))?;
        Ok(made)
    }

    pub fn get_session(&self, id: &SessionId) -> Result<StoredSession, StoreError> {
        session_on(&lock(&self.reader), id)
    }

    /// The workspace's sessions, in the order [`Session::oldest_first`] gives them.
    pub fn list_sessions(&self, workspace_id: &WorkspaceId) -> Result<Vec<Session>, StoreError> {
        sessions_on(&lock(&self.reader), workspace_id)
    }
}
