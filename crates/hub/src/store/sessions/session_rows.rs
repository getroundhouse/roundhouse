use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::model::{
    Account, AccountId, AccountSource, AgentKind, AttachmentId, ClientRequestId, Draft, Follow, Interaction, ModelName,
    QueuedPrompt, Rev, RunId, Session, SessionId, SessionStatus, Title, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::super::accounts::name_account;
use super::super::drafts::forget_drafts;
use super::super::follows::call_off_chat_follows_on;
use super::super::made::{Made, inserted, made_by};
use super::super::started_by::{started_by_at, started_by_column};
use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, StoredSession, columns, current_rev, json_at, lock, maybe_text_at,
    required_json_at, rev_of, seq_column, seq_of, text_at, text_of,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    /// When naming it brought when the account was last used up to the session's last send.
    pub(crate) account: Option<Account>,
    /// Whether the session's cache is to be forgotten, as [`forgets_cache`] says.
    pub(crate) forgot_cache: bool,
}

columns! {
    /// A session's columns, then what a read adds: the follows it has open, as JSON, from the follows table, since a
    /// session's follows outlive each other, and its revision, which the follows' triggers move too.
    pub(in super::super) struct SessionColumns {
        id, workspace_id, agent, model, mode, status, last_seq, created_at_ms, updated_at_ms, agent_session_id,
        agent_opened, title, closed_at_ms, reply_seq, read_seq, background_tasks, title_source, queued, queue_held,
        turn_started_at_ms, effort, account_id, user_active_at_ms, draft, decision_draft, untaken, open_approvals,
        reply_outcome, agent_capabilities, account_source, placed_automatically, needs_an_account, conversation,
        started_by,
    } then {
        follows = "(SELECT json_group_array(json_object('id', id, 'session_id', session_id, 'workspace_id', workspace_id,
            'number', number, 'call', call, 'until', until, 'started_at_ms', started_at_ms, 'watching', json(watch),
            'told_by', told_by, 'kind', kind))
            FROM (SELECT * FROM follows WHERE follows.session_id = sessions.id AND ended_at_ms IS NULL
                ORDER BY started_at_ms, id))",
        rev,
    }
    written as SessionValues with { client_request_id }, updatable
}

/// NULL when nothing is typed.
pub(in super::super) fn draft_column(draft: &Draft) -> serde_json::Result<Option<String>> {
    (!draft.is_empty()).then(|| serde_json::to_string(draft)).transpose()
}

pub(in super::super) fn session_from_row(row: &Row) -> rusqlite::Result<StoredSession> {
    let c = SessionColumns::at(0);
    // Written by the query, from the follows table, so one it can't read is a query that doesn't match `Follow`.
    let follows: Vec<Follow> = required_json_at(row, c.follows)?;
    Ok(StoredSession {
        session: Session {
            id: row.at::<String>(c.id)?.into(),
            workspace_id: row.at::<String>(c.workspace_id)?.into(),
            agent: text_at::<AgentKind>(row, c.agent)?,
            model: text_at(row, c.model)?,
            mode: required_json_at::<ApprovalMode>(row, c.mode)?,
            status: text_at(row, c.status)?,
            last_seq: seq_of(row, c.last_seq)?,
            created_at_ms: row.at(c.created_at_ms)?,
            started_by: started_by_at(row, c.started_by)?,
            updated_at_ms: row.at(c.updated_at_ms)?,
            title: row.at::<Option<String>>(c.title)?.map(Title::stored),
            closed_at_ms: row.at(c.closed_at_ms)?,
            reply_seq: seq_of(row, c.reply_seq)?,
            // An outcome this build doesn't know is `Unknown`, as any is.
            reply_outcome: maybe_text_at(row, c.reply_outcome)?,
            read_seq: seq_of(row, c.read_seq)?,
            // Written only by this hub, as JSON. Anything it can't read is nothing it knows to be running.
            background_tasks: json_at(row, c.background_tasks)?.unwrap_or_default(),
            title_source: text_at(row, c.title_source)?,
            queued: required_json_at::<Vec<QueuedPrompt>>(row, c.queued)?,
            queue_held: row.at(c.queue_held)?,
            placed_automatically: row.at(c.placed_automatically)?,
            needs_an_account: row.at(c.needs_an_account)?,
            // The device that has the conversation, written only by this hub, as JSON, while the mode is on. One it
            // can't read is as good as the mode being off.
            interaction: json_at(row, c.conversation)?
                .map_or(Interaction::Typing, |device| Interaction::Conversation { device }),
            turn_started_at_ms: row.at(c.turn_started_at_ms)?,
            effort: text_at(row, c.effort)?,
            account: row.at::<Option<String>>(c.account_id)?.map(AccountId::from),
            account_source: maybe_text_at::<AccountSource>(row, c.account_source)?,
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
            agent_opened: Some(row.at(c.agent_opened)?),
            agent_capabilities: json_at(row, c.agent_capabilities)?,
            follows,
            rev: rev_of(row, c.rev)?,
        },
        agent_session_id: row.at::<Option<String>>(c.agent_session_id)?.map(Into::into),
        agent_opened: row.at(c.agent_opened)?,
    })
}

fn with_session_values<R>(
    stored: &StoredSession,
    client_request_id: Option<&ClientRequestId>,
    write: impl FnOnce(SessionValues<'_>) -> Result<R, StoreError>,
) -> Result<R, StoreError> {
    let session = &stored.session;
    let values = SessionValues {
        id: &session.id.as_str(),
        workspace_id: &session.workspace_id.as_str(),
        agent: &text_of(&session.agent),
        model: &session.model.as_str(),
        mode: &serde_json::to_string(&session.mode)?,
        status: &text_of(&session.status),
        last_seq: &seq_column(session.last_seq),
        created_at_ms: &session.created_at_ms,
        updated_at_ms: &session.updated_at_ms,
        agent_session_id: &stored.agent_session_id.as_ref().map(protocol::model::AgentSessionId::as_str),
        agent_opened: &stored.agent_opened,
        title: &session.title.as_deref(),
        closed_at_ms: &session.closed_at_ms,
        reply_seq: &seq_column(session.reply_seq),
        read_seq: &seq_column(session.read_seq),
        background_tasks: &serde_json::to_string(&session.background_tasks)?,
        title_source: &text_of(&session.title_source),
        queued: &serde_json::to_string(&session.queued)?,
        queue_held: &session.queue_held,
        turn_started_at_ms: &session.turn_started_at_ms,
        effort: &text_of(&session.effort),
        account_id: &session.account.as_ref().map(AccountId::as_str),
        user_active_at_ms: &session.user_active_at_ms,
        draft: &draft_column(&session.draft)?,
        decision_draft: &session.decision_draft.as_ref().map(serde_json::to_string).transpose()?,
        untaken: &serde_json::to_string(session.untaken.as_deref().unwrap_or_default())?,
        open_approvals: &serde_json::to_string(&session.open_approvals)?,
        reply_outcome: &session.reply_outcome.as_ref().map(text_of),
        agent_capabilities: &session.agent_capabilities.as_ref().map(serde_json::to_string).transpose()?,
        account_source: &session.account_source.as_ref().map(text_of),
        placed_automatically: &session.placed_automatically,
        needs_an_account: &session.needs_an_account,
        conversation: &session.interaction.device().map(serde_json::to_string).transpose()?,
        started_by: &started_by_column(&session.started_by)?,
        client_request_id: &client_request_id.map(ClientRequestId::as_str),
    };
    write(values)
}

impl Store {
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
        let session = &stored.session;
        with_session_values(stored, client_request_id, |values| {
            tx.execute(&format!("INSERT INTO sessions {}", SessionValues::INSERT), values.params())?;
            Ok(())
        })?;
        // Making a chat is doing something in its workspace.
        tx.execute(
            "UPDATE workspaces SET user_active_at_ms = ? WHERE id = ?",
            params![session.created_at_ms, session.workspace_id.as_str()],
        )?;
        let made = inserted(&tx, session.id.as_str())?;
        tx.commit()?;
        Ok(made)
    }

    /// Replaces the columns of an existing session row using [`SessionValues`], letting SQLite triggers assign the new
    /// revision.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_update_session(&self, session: &Session) -> Result<Session, StoreError> {
        let existing = self.get_session(&session.id)?;
        let stored = StoredSession {
            session: session.clone(),
            agent_session_id: existing.agent_session_id,
            agent_opened: session.agent_opened.unwrap_or(existing.agent_opened),
        };
        with_session_values(&stored, None, |values| {
            let sql = format!("UPDATE sessions SET {} WHERE id = ?", SessionValues::UPDATE_SET);
            lock(&self.writer).execute(&sql, values.update_params(&session.id.as_str()))?;
            Ok(())
        })?;
        self.get_session(&session.id).map(|stored| stored.session)
    }

    pub fn get_session(&self, id: &SessionId) -> Result<StoredSession, StoreError> {
        lock(&self.reader)
            .query_row(
                &format!("SELECT {} FROM sessions WHERE id = ?", SessionColumns::LIST),
                [id.as_str()],
                session_from_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "session", id: id.to_string() })
    }

    /// The run that last recorded what its worker numbered, and its number.
    pub fn recorded_from_worker(&self, id: &SessionId) -> Result<Option<(RunId, u64)>, StoreError> {
        columns! {
            struct Recorded { recorded_run, recorded_through }
        }
        let c = Recorded::at(0);
        let found: Option<(Option<i64>, Option<i64>)> = lock(&self.reader)
            .query_row(&format!("SELECT {} FROM sessions WHERE id = ?", Recorded::LIST), [id.as_str()], |row| {
                Ok((row.at(c.recorded_run)?, row.at(c.recorded_through)?))
            })
            .optional()?;
        Ok(match found {
            Some((Some(run), Some(through))) => Some((RunId::new(run.cast_unsigned()), through.cast_unsigned())),
            _ => None,
        })
    }

    /// The workspace's sessions, in the order [`Session::oldest_first`] gives them.
    pub fn list_sessions(&self, workspace_id: &WorkspaceId) -> Result<Vec<Session>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM sessions WHERE workspace_id = ? ORDER BY created_at_ms, id",
            SessionColumns::LIST
        ))?;
        let rows = statement.query_map([workspace_id.as_str()], session_from_row)?;
        let sessions = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(sessions.into_iter().map(|s| s.session).collect())
    }

    /// Changes the session's settings as [`set_settings`] says, where no event says they changed.
    pub fn set_session_settings(&self, id: &SessionId, change: &Settings) -> Result<(), StoreError> {
        set_settings(&lock(&self.writer), id, change)
    }

    /// No agent under another login is left and its next launch runs under it, so the limits shown and what the person
    /// sends from here are that account's. Says whether another account's cache is to be forgotten, as
    /// [`forgets_cache`] says. One transaction, so a hub that stops partway leaves the session as it was.
    pub(crate) fn move_session(&self, id: &SessionId, account: &AccountId) -> Result<Moved, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        // Only where it changes, since the revision moves on whatever sets it, even to what it was.
        tx.execute(
            "UPDATE sessions SET account_source = 'hub' WHERE id = ? AND account_source IS NOT 'hub'",
            [id.as_str()],
        )?;
        // The person chose it, so Automatic no longer did, and it's on an account.
        tx.execute(
            "UPDATE sessions SET placed_automatically = 0, needs_an_account = 0
                 WHERE id = ? AND (placed_automatically OR needs_an_account)",
            [id.as_str()],
        )?;
        let named = name_account(&tx, id, Some(account))?;
        let forgot_cache = forgets_cache(named.before.as_ref(), account);
        tx.commit()?;
        Ok(Moved { account: named.account, forgot_cache })
    }

    /// Holds the session's queue without an event to say so, since what holds it is a stop kept for an agent the hub
    /// can't reach, which the turn's own end may then outrun. Says whether it wasn't held already.
    pub fn hold_queue(&self, id: &SessionId) -> Result<bool, StoreError> {
        self.lasting(|tx| {
            let held = "UPDATE sessions SET queue_held = 1 WHERE id = ? AND NOT queue_held";
            Ok(tx.execute(held, [id.as_str()])? > 0)
        })
    }

    /// Closes the session, or opens it again with `None`. Its draft goes as it closes, with any answer being typed, and
    /// each file the draft named that nothing else will send, which this returns, so the caller lets go of their bytes
    /// too. Its follows are called off, and its agent hears of each told through the queue if it goes on, once it's
    /// opened again. One transaction, so a draft kept meanwhile either comes first and goes too, or finds the session
    /// closed.
    pub fn set_session_closed(
        &self,
        id: &SessionId,
        closed_at_ms: Option<i64>,
    ) -> Result<Vec<AttachmentId>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(at_ms) = closed_at_ms {
            call_off_chat_follows_on(&tx, id, at_ms)?;
        }
        tx.execute("UPDATE sessions SET closed_at_ms = ? WHERE id = ?", params![closed_at_ms, id.as_str()])?;
        let let_go_of = if closed_at_ms.is_some() { forget_drafts(&tx, id)? } else { Vec::new() };
        tx.commit()?;
        Ok(let_go_of)
    }

    /// Deletes the session if it's unused, with what it knows of any files added to it. `None`, leaving it be, once
    /// anything has been sent. One transaction, so a prompt being recorded either comes first and keeps the session, or
    /// finds it gone.
    pub fn delete_unused_session(&self, id: &SessionId) -> Result<Option<(Session, Rev)>, StoreError> {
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
        tx.execute("DELETE FROM attachments WHERE session_id = ?", [id.as_str()])?;
        tx.execute("DELETE FROM sessions WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        tx.commit()?;
        Ok(Some((stored.session, rev)))
    }

    /// In a turn or in the background.
    pub fn active_session_ids(&self) -> Result<Vec<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct Active { id, status }
        }
        let c = Active::at(0);
        let mut statement = conn.prepare_cached(&format!("SELECT {} FROM sessions", Active::LIST))?;
        let rows = statement.query_map([], |row| {
            Ok((SessionId::from(row.at::<String>(c.id)?), text_at::<SessionStatus>(row, c.status)?))
        })?;
        let mut active = Vec::new();
        for row in rows {
            let (id, status) = row?;
            if status.is_active() {
                active.push(id);
            }
        }
        Ok(active)
    }
}

/// Another account's cache may not hold it, as one in another organization doesn't, so after one, or after a record
/// that named none, nothing is cached, and the first request under `account` isn't taken for one that found the cache
/// expired.
pub(in super::super) fn forgets_cache(before: Option<&AccountId>, account: &AccountId) -> bool {
    before != Some(account)
}

/// Sets the session's model, mode and effort in one statement. One that's `None` is left as it is.
pub(in super::super) fn set_settings(conn: &Connection, id: &SessionId, change: &Settings) -> Result<(), StoreError> {
    let Settings { model, mode, effort, .. } = change;
    conn.execute(
        "UPDATE sessions
             SET model = COALESCE(?, model), mode = COALESCE(?, mode), effort = COALESCE(?, effort)
             WHERE id = ?",
        params![
            model.as_ref().map(ModelName::as_str),
            mode.as_ref().map(serde_json::to_string).transpose()?,
            effort.as_ref().map(text_of),
            id.as_str()
        ],
    )?;
    Ok(())
}
