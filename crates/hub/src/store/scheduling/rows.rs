use protocol::capability::approvals::ApprovalMode;
use protocol::model::{
    ApprovalId, ClientMessageId, Interaction, RunId, SessionId, SetupStatus, WorkspaceId, WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::super::approvals::open_on;
use super::super::archive_after_turn::cancel_for_chat;
use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, json_at, lock, required_json_at, seq_column, seq_of,
    text_at, text_of,
};
use crate::scheduling::{Conversation, Hold, PromptRecord, SavedSession, SessionControl, Unconfirmed};

/// Yet to be settled, whether or not it's on its way.
pub(in crate::store) const WAITING: &str = "json_extract(disposition, '$.state') IN ('queued', 'pending')";

/// Both outcomes use the partial index in `chat_scheduling.sql`.
const UNCONFIRMED: &str = "coalesce(json_extract(disposition, '$.how.failed.failed'),
             json_extract(disposition, '$.how.withdrawn.failed.failed')) = 'unconfirmed'";

columns! {
    struct PromptColumns { id, prompt, source, origin, compaction, intent, disposition, logged }
    written as PromptValues with { session_id, position }
}

columns! {
    struct SessionColumns { control, handoff, launch, execution, ended, goal, cursor, answered }
    written as SessionValues with { session_id }
}

columns! {
    struct UnconfirmedColumns { id, withdrawn = "json_type(disposition, '$.how.withdrawn') IS NOT NULL" }
}

columns! {
    struct ConversationColumns { agent, agent_session_id, agent_opened, mode }
}

columns! {
    struct HoldColumns { workspace = "w.id", closed = "c.closed_at_ms IS NOT NULL", status = "w.status", setup = "w.setup" }
}

impl Store {
    pub(crate) fn saved_session(&self, session: &SessionId) -> Result<SavedSession, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        read_session(&tx, session)
    }
}

/// A chat with nothing recorded is as it was when it opened.
pub(in crate::store) fn read_session(tx: &Transaction<'_>, session: &SessionId) -> Result<SavedSession, StoreError> {
    let c = SessionColumns::at(0);
    let query = format!("SELECT {} FROM scheduled_sessions WHERE session_id = ?", SessionColumns::LIST);
    let read = |row: &Row<'_>| {
        let handoff = row.at::<Option<String>>(c.handoff)?.map(Into::into);
        let (goal, cursor) = (json_at(row, c.goal)?, row.at::<Option<Vec<u8>>>(c.cursor)?);
        Ok((
            required_json_at(row, c.control)?,
            handoff,
            row.at::<Option<i64>>(c.launch)?.map(|run| RunId::new(run.cast_unsigned())),
            json_at(row, c.execution)?,
            json_at(row, c.ended)?,
            goal,
            cursor,
            required_json_at(row, c.answered)?,
        ))
    };
    let saved = tx.prepare_cached(&query)?.query_row([session.as_str()], read).optional()?;
    let (control, handoff, launch, execution, ended, goal, cursor, answered) = saved.unwrap_or_default();
    let cursor = cursor.map(|bytes| rrpc::decode(&bytes)).transpose().map_err(|_| unreadable("cursor"))?;
    let queue = read_queue(tx, session)?;
    let unconfirmed = read_unconfirmed(tx, session)?;
    let hold = read_hold(tx, session)?;
    let (conversation, mode) = read_conversation(tx, session)?;
    let interaction = read_interaction(tx, session)?;
    let undecided = read_undecided(tx, session)?;
    Ok(SavedSession {
        control,
        queue,
        unconfirmed,
        handoff,
        launch,
        execution,
        ended,
        goal,
        cursor,
        hold,
        conversation,
        mode,
        interaction,
        answered,
        undecided,
    })
}

pub(super) fn read_undecided(tx: &Transaction<'_>, session: &SessionId) -> Result<Vec<ApprovalId>, StoreError> {
    Ok(open_on(tx, session)?.into_iter().map(|open| open.approval_id).collect())
}

/// Stopping or failing also cancels an archive that the chat asked for after its turn.
pub(super) fn write_session(tx: &Transaction<'_>, session: &SessionId, saved: &SavedSession) -> Result<(), StoreError> {
    if saved.control != SessionControl::Active {
        cancel_for_chat(tx, session)?;
    }
    let cursor = saved.cursor.map(rrpc::encode).transpose().map_err(|_| unreadable("cursor"))?;
    let row = SessionValues {
        control: &serde_json::to_string(&saved.control)?,
        handoff: &saved.handoff.as_ref().map(ClientMessageId::as_str),
        launch: &saved.launch.map(|run| run.get().cast_signed()),
        execution: &saved.execution.as_ref().map(serde_json::to_string).transpose()?,
        ended: &saved.ended.as_ref().map(serde_json::to_string).transpose()?,
        goal: &saved.goal.as_ref().map(serde_json::to_string).transpose()?,
        cursor: &cursor,
        answered: &serde_json::to_string(&saved.answered)?,
        session_id: &session.as_str(),
    };
    let write = format!("INSERT OR REPLACE INTO scheduled_sessions {}", SessionValues::INSERT);
    tx.prepare_cached(&write)?.execute(row.params())?;
    Ok(())
}

fn unreadable(column: &'static str) -> StoreError {
    StoreError::NotFound { kind: "readable column", id: column.into() }
}

fn read_queue(tx: &Transaction<'_>, session: &SessionId) -> Result<Vec<PromptRecord>, StoreError> {
    let query = format!(
        "SELECT {} FROM scheduled_prompts WHERE session_id = ? AND {WAITING} ORDER BY position",
        PromptColumns::LIST
    );
    let mut statement = tx.prepare_cached(&query)?;
    Ok(statement.query_map([session.as_str()], prompt_from)?.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn read_unconfirmed(tx: &Transaction<'_>, session: &SessionId) -> Result<Vec<Unconfirmed>, StoreError> {
    let query = format!(
        "SELECT {} FROM scheduled_prompts WHERE session_id = ? AND {UNCONFIRMED} ORDER BY logged",
        UnconfirmedColumns::LIST
    );
    let c = UnconfirmedColumns::at(0);
    let mut statement = tx.prepare_cached(&query)?;
    let rows = statement.query_map([session.as_str()], |row| {
        Ok(Unconfirmed { id: row.at::<String>(c.id)?.into(), withdrawn: row.at(c.withdrawn)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(in crate::store) fn chat_has_waiting_prompt(conn: &Connection, session: &SessionId) -> rusqlite::Result<bool> {
    let query = format!("SELECT EXISTS (SELECT 1 FROM scheduled_prompts WHERE session_id = ? AND {WAITING})");
    conn.prepare_cached(&query)?.query_row([session.as_str()], OneValue::read)
}

/// In any of its chats, even a closed one.
pub(in crate::store) fn prompt_waits_in(conn: &Connection, workspace: &WorkspaceId) -> rusqlite::Result<bool> {
    let query = format!(
        "SELECT EXISTS (SELECT 1 FROM scheduled_prompts JOIN chats ON chats.id = session_id
          WHERE workspace_id = ? AND {WAITING})"
    );
    conn.prepare_cached(&query)?.query_row([workspace.as_str()], OneValue::read)
}

pub(super) fn read_prompt(
    conn: &Connection,
    session: &SessionId,
    id: &ClientMessageId,
) -> Result<Option<PromptRecord>, StoreError> {
    let query = format!("SELECT {} FROM scheduled_prompts WHERE session_id = ? AND id = ?", PromptColumns::LIST);
    Ok(conn.prepare_cached(&query)?.query_row([session.as_str(), id.as_str()], prompt_from).optional()?)
}

fn prompt_from(row: &Row<'_>) -> rusqlite::Result<PromptRecord> {
    let c = PromptColumns::at(0);
    Ok(PromptRecord {
        id: row.at::<String>(c.id)?.into(),
        prompt: required_json_at(row, c.prompt)?,
        from: required_json_at(row, c.source)?,
        origin: text_at(row, c.origin)?,
        compaction: json_at(row, c.compaction)?,
        intent: text_at(row, c.intent)?,
        disposition: required_json_at(row, c.disposition)?,
        logged: row.at::<Option<i64>>(c.logged)?.map(|_| seq_of(row, c.logged)).transpose()?,
    })
}

/// Last, wherever it was before.
pub(super) fn append_prompt(
    tx: &Transaction<'_>,
    session: &SessionId,
    prompt: &PromptRecord,
) -> Result<(), StoreError> {
    let position = tx.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM scheduled_prompts WHERE session_id = ?",
        [session.as_str()],
        OneValue::read::<i64>,
    )?;
    let row = PromptValues {
        id: &prompt.id.as_str(),
        prompt: &serde_json::to_string(&prompt.prompt)?,
        source: &serde_json::to_string(&prompt.from)?,
        origin: &text_of(&prompt.origin),
        compaction: &prompt.compaction.as_ref().map(serde_json::to_string).transpose()?,
        intent: &text_of(&prompt.intent),
        disposition: &serde_json::to_string(&prompt.disposition)?,
        logged: &prompt.logged.map(seq_column),
        session_id: &session.as_str(),
        position: &position,
    };
    let write = format!("INSERT OR REPLACE INTO scheduled_prompts {}", PromptValues::INSERT);
    tx.prepare_cached(&write)?.execute(row.params())?;
    Ok(())
}

/// It keeps its place.
pub(super) fn rewrite_prompt(
    tx: &Transaction<'_>,
    session: &SessionId,
    prompt: &PromptRecord,
) -> Result<(), StoreError> {
    let compaction = prompt.compaction.as_ref().map(serde_json::to_string).transpose()?;
    let (written, from) = (serde_json::to_string(&prompt.prompt)?, serde_json::to_string(&prompt.from)?);
    tx.prepare_cached(
        "UPDATE scheduled_prompts SET prompt = ?, source = ?, compaction = ? WHERE session_id = ? AND id = ?",
    )?
    .execute(params![written, from, compaction, session.as_str(), prompt.id.as_str()])?;
    settle_prompt(tx, session, prompt)
}

/// It keeps its place, content and intent.
pub(super) fn settle_prompt(
    tx: &Transaction<'_>,
    session: &SessionId,
    prompt: &PromptRecord,
) -> Result<(), StoreError> {
    let (disposition, logged) = (serde_json::to_string(&prompt.disposition)?, prompt.logged.map(seq_column));
    tx.prepare_cached("UPDATE scheduled_prompts SET disposition = ?, logged = ? WHERE session_id = ? AND id = ?")?
        .execute(params![disposition, logged, session.as_str(), prompt.id.as_str()])?;
    Ok(())
}

/// With the mode its next run is to be in.
pub(super) fn read_conversation(
    tx: &Transaction<'_>,
    session: &SessionId,
) -> Result<(Conversation, ApprovalMode), StoreError> {
    let c = ConversationColumns::at(0);
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", ConversationColumns::LIST);
    let read = |row: &Row<'_>| {
        let id = row.at::<Option<String>>(c.agent_session_id)?.map(Into::into);
        let conversation = Conversation { agent: text_at(row, c.agent)?, id, opened: row.at(c.agent_opened)? };
        Ok((conversation, required_json_at(row, c.mode)?))
    };
    Ok(tx.prepare_cached(&query)?.query_row([session.as_str()], read)?)
}

fn read_interaction(tx: &Transaction<'_>, session: &SessionId) -> Result<Interaction, StoreError> {
    let query = "SELECT conversation FROM chats WHERE id = ?";
    let device = tx.prepare_cached(query)?.query_row([session.as_str()], |row| json_at(row, OneValue))?;
    Ok(device.map_or(Interaction::Typing, |device| Interaction::Conversation { device }))
}

/// Whether the workspace waits to hear if it can be archived, which can still leave it as it was.
pub(super) fn archive_undecided(tx: &Transaction<'_>, session: &SessionId) -> Result<bool, StoreError> {
    let query = "SELECT w.status = ? FROM chats c JOIN workspaces w ON c.workspace_id = w.id WHERE c.id = ?";
    let archiving: bool = tx
        .prepare_cached(query)?
        .query_row(params![text_of(&WorkspaceStatus::Archiving), session.as_str()], OneValue::read)?;
    Ok(archiving && read_hold(tx, session)? == Some(Hold::WorkspaceUnavailable))
}

/// A workspace whose setup hasn't started has none to wait for, as far as its record says.
pub(super) fn read_hold(tx: &Transaction<'_>, session: &SessionId) -> Result<Option<Hold>, StoreError> {
    let c = HoldColumns::at(0);
    let query =
        format!("SELECT {} FROM chats c JOIN workspaces w ON c.workspace_id = w.id WHERE c.id = ?", HoldColumns::LIST);
    let read = |row: &Row<'_>| {
        Ok((
            row.at::<String>(c.workspace)?,
            row.at::<bool>(c.closed)?,
            text_at::<WorkspaceStatus>(row, c.status)?,
            required_json_at::<SetupStatus>(row, c.setup)?,
        ))
    };
    let (workspace, closed, status, setup) = tx.prepare_cached(&query)?.query_row([session.as_str()], read)?;
    if status == WorkspaceStatus::Archiving && super::super::lifecycle::stopping(tx, &workspace.into())? {
        return Ok(Some(Hold::EndingForArchive));
    }
    if closed {
        return Ok(Some(Hold::ChatClosed));
    }
    if status != WorkspaceStatus::Ready {
        return Ok(Some(Hold::WorkspaceUnavailable));
    }
    Ok(match setup {
        SetupStatus::Running => Some(Hold::SetupRunning),
        SetupStatus::NotStarted | SetupStatus::Succeeded | SetupStatus::Failed { .. } | SetupStatus::Unknown => None,
    })
}
