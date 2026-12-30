use protocol::capability::approvals::ApprovalMode;
use protocol::model::{
    ApprovalId, ChatId, ClientMessageId, DeviceId, Interaction, RunId, SetupStatus, WorkspaceId, WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::super::approvals::open_on;
use super::super::database::bump;
use super::super::{
    ByColumn, Columns, Fact, OneValue, StoreError, columns, json_at, required_json_at, seq_column, seq_of, text_at,
    text_of,
};
use super::Commit;
use super::activity::Phase;
use crate::scheduling::{Attempt, Conversation, Disposition, Ending, Hold, PromptRecord, SavedSchedule};

impl super::super::Store {
    pub(crate) fn recorded_execution(
        &self,
        chat: &ChatId,
    ) -> Result<Option<protocol::worker::executions::Execution>, StoreError> {
        let conn = super::super::lock(&self.reader);
        let mut query = conn.prepare_cached("SELECT execution FROM scheduled_sessions WHERE session_id = ?")?;
        Ok(query.query_row([chat.as_str()], |row| json_at(row, OneValue)).optional()?.flatten())
    }
}

/// Keep the predicate identical to the partial index `prompts_by_state`.
pub(in crate::store) const WAITING: &str =
    "(json_extract(disposition, '$.state') = 'queued' OR json_extract(disposition, '$.state') = 'pending')";

columns! {
    struct PromptColumns { id, revision, prompt, source, device, origin, compaction, intent, disposition, logged }
    written as PromptValues with { session_id, position }
}

columns! {
    struct ScheduleColumns { control, handoff, launch, execution, goal, cursor, answered, finished_through }
    written as ScheduleValues with { session_id }
}

columns! {
    struct ConversationColumns { agent, agent_session_id, agent_opened, mode }
}

columns! {
    struct HoldColumns { workspace = "w.id", closed = "c.closed_at_ms IS NOT NULL", status = "w.status", setup = "w.setup" }
}

/// A chat with nothing recorded is as it was when it opened.
pub(in crate::store) fn read_schedule(tx: &Transaction<'_>, chat: &ChatId) -> Result<SavedSchedule, StoreError> {
    schedule_with_queue(tx, chat, read_queue(tx, chat)?)
}

pub(in crate::store) fn schedule_with_queue<P>(
    tx: &Transaction<'_>,
    chat: &ChatId,
    queue: Vec<P>,
) -> Result<SavedSchedule<P>, StoreError> {
    let c = ScheduleColumns::at(0);
    let query = format!("SELECT {} FROM scheduled_sessions WHERE session_id = ?", ScheduleColumns::LIST);
    let read = |row: &Row<'_>| {
        let handoff = row.at::<Option<String>>(c.handoff)?.map(Into::into);
        let (goal, cursor) = (json_at(row, c.goal)?, row.at::<Option<Vec<u8>>>(c.cursor)?);
        Ok((
            required_json_at(row, c.control)?,
            handoff,
            row.at::<Option<i64>>(c.launch)?.map(|run| RunId::new(run.cast_unsigned())),
            json_at(row, c.execution)?,
            goal,
            cursor,
            required_json_at(row, c.answered)?,
            row.at::<Option<i64>>(c.finished_through)?.map(i64::cast_unsigned),
        ))
    };
    let saved = tx.prepare_cached(&query)?.query_row([chat.as_str()], read).optional()?;
    let (control, handoff, launch, execution, goal, cursor, answered, finished_through) = saved.unwrap_or_default();
    let cursor = cursor.map(|bytes| rrpc::decode(&bytes)).transpose().map_err(|_| unreadable("cursor"))?;
    let undecided = read_undecided(tx, chat)?;
    let hold = read_hold(tx, chat)?;
    let (conversation, mode) = read_conversation(tx, chat)?;
    let interaction = read_interaction(tx, chat)?;
    Ok(SavedSchedule {
        control,
        queue,
        handoff,
        launch,
        execution,
        finished_through,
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

pub(super) fn read_undecided(tx: &Transaction<'_>, chat: &ChatId) -> Result<Vec<ApprovalId>, StoreError> {
    Ok(open_on(tx, chat)?.into_iter().map(|open| open.approval_id).collect())
}

/// A report can leave the same wait in place. Only entry into a new wait or interruption gets a revision.
/// Turn results stamp their reply and any failure together in `turn_replied`.
pub(super) fn save_changes(
    tx: &Commit<'_>,
    chat: &ChatId,
    before: Phase,
    saved: &SavedSchedule,
) -> Result<bool, StoreError> {
    write_schedule(tx, chat, saved)?;
    let after = Phase::saved(saved);
    if before == after {
        return Ok(false);
    }
    let changed = match after {
        Phase::WaitingApproval | Phase::Interrupted => {
            let since = bump(tx, "rev")?;
            tx.prepare_cached("UPDATE chats SET blocked_since = ? WHERE id = ?")?
                .execute(rusqlite::params![since, chat.as_str()])?
        }
        Phase::Running | Phase::Idle | Phase::Background => {
            let cleared = tx
                .prepare_cached(
                    "UPDATE chats SET blocked_since = 0 WHERE id = ?1 AND blocked_since <> 0
                AND (?2 OR reply_outcome IS NOT 'error')",
                )?
                .execute(rusqlite::params![chat.as_str(), after == Phase::Running])?;
            // The worker can resume the same turn without writing a new event or chat revision.
            if cleared > 0 {
                bump(tx, "rev")?;
            }
            cleared
        }
    };
    Ok(changed > 0)
}

/// The cursor moves with every report. SQLite compares the rest with the row this replaces.
pub(super) fn write_schedule(tx: &Commit<'_>, chat: &ChatId, saved: &SavedSchedule) -> Result<(), StoreError> {
    let cursor = saved.cursor.map(rrpc::encode).transpose().map_err(|_| unreadable("cursor"))?;
    let row = ScheduleValues {
        control: &serde_json::to_string(&saved.control)?,
        handoff: &saved.handoff.as_ref().map(ClientMessageId::as_str),
        launch: &saved.launch.map(|run| run.get().cast_signed()),
        finished_through: &saved.finished_through.map(u64::cast_signed),
        execution: &saved.execution.as_ref().map(serde_json::to_string).transpose()?,
        goal: &saved.goal.as_ref().map(serde_json::to_string).transpose()?,
        cursor: &cursor,
        answered: &serde_json::to_string(&saved.answered)?,
        session_id: &chat.as_str(),
    };
    let same = "SELECT EXISTS (SELECT 1 FROM scheduled_sessions WHERE session_id = ?
        AND (control, handoff, launch, finished_through, execution, goal, answered) IS (?, ?, ?, ?, ?, ?, ?))";
    let ScheduleValues { control, handoff, launch, finished_through, execution, goal, answered, session_id, .. } = row;
    let work = params![session_id, control, handoff, launch, finished_through, execution, goal, answered];
    if !tx.prepare_cached(same)?.query_row(work, OneValue::read::<bool>)? {
        tx.changed(Fact::Work);
    }
    let write = format!("INSERT OR REPLACE INTO scheduled_sessions {}", ScheduleValues::INSERT);
    tx.prepare_cached(&write)?.execute(row.params())?;
    Ok(())
}

fn unreadable(column: &'static str) -> StoreError {
    StoreError::NotFound { kind: "readable column", id: column.into() }
}

pub(super) fn read_queue(tx: &Transaction<'_>, chat: &ChatId) -> Result<Vec<PromptRecord>, StoreError> {
    let query = format!(
        "SELECT {} FROM scheduled_prompts WHERE session_id = ? AND {WAITING} ORDER BY position",
        PromptColumns::LIST
    );
    let mut statement = tx.prepare_cached(&query)?;
    Ok(statement.query_map([chat.as_str()], prompt_from)?.collect::<rusqlite::Result<_>>()?)
}

/// In any of its chats, even a closed one.
pub(in crate::store) fn prompt_waits_in(conn: &Connection, workspace: &WorkspaceId) -> rusqlite::Result<bool> {
    let query = format!(
        "SELECT EXISTS (SELECT 1 FROM scheduled_prompts JOIN chats ON chats.id = session_id
          WHERE workspace_id = ? AND {WAITING})"
    );
    conn.prepare_cached(&query)?.query_row([workspace.as_str()], OneValue::read)
}

/// A prompt the worker can still answer for, including one withdrawn during handoff.
pub(super) fn read_prompt(
    conn: &Connection,
    chat: &ChatId,
    id: &ClientMessageId,
) -> Result<Option<PromptRecord>, StoreError> {
    let query = format!(
        "SELECT {} FROM scheduled_prompts WHERE session_id = ? AND id = ? AND prompt IS NOT NULL",
        PromptColumns::LIST
    );
    Ok(conn.prepare_cached(&query)?.query_row([chat.as_str(), id.as_str()], prompt_from).optional()?)
}

fn prompt_from(row: &Row<'_>) -> rusqlite::Result<PromptRecord> {
    let c = PromptColumns::at(0);
    Ok(PromptRecord {
        id: row.at::<String>(c.id)?.into(),
        revision: row.at(c.revision)?,
        prompt: required_json_at(row, c.prompt)?,
        from: required_json_at(row, c.source)?,
        device: row.at::<Option<String>>(c.device)?.map(DeviceId::from),
        origin: text_at(row, c.origin)?,
        compaction: json_at(row, c.compaction)?,
        intent: text_at(row, c.intent)?,
        disposition: required_json_at(row, c.disposition)?,
        logged: row.at::<Option<i64>>(c.logged)?.map(|_| seq_of(row, c.logged)).transpose()?,
    })
}

/// Last, wherever it was before.
pub(super) fn append_prompt(tx: &Transaction<'_>, chat: &ChatId, prompt: &PromptRecord) -> Result<(), StoreError> {
    let position = tx.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM scheduled_prompts WHERE session_id = ?",
        [chat.as_str()],
        OneValue::read::<i64>,
    )?;
    let row = PromptValues {
        id: &prompt.id.as_str(),
        revision: &prompt.revision,
        prompt: &serde_json::to_string(&prompt.prompt)?,
        source: &serde_json::to_string(&prompt.from)?,
        device: &prompt.device.as_ref().map(DeviceId::as_str),
        origin: &text_of(&prompt.origin),
        compaction: &prompt.compaction.as_ref().map(serde_json::to_string).transpose()?,
        intent: &text_of(&prompt.intent),
        disposition: &serde_json::to_string(&prompt.disposition)?,
        logged: &prompt.logged.map(seq_column),
        session_id: &chat.as_str(),
        position: &position,
    };
    let write = format!("INSERT OR REPLACE INTO scheduled_prompts {}", PromptValues::INSERT);
    tx.prepare_cached(&write)?.execute(row.params())?;
    Ok(())
}

/// It keeps its place.
pub(super) fn rewrite_prompt(tx: &Transaction<'_>, chat: &ChatId, prompt: &PromptRecord) -> Result<(), StoreError> {
    let compaction = prompt.compaction.as_ref().map(serde_json::to_string).transpose()?;
    let (written, from) = (serde_json::to_string(&prompt.prompt)?, serde_json::to_string(&prompt.from)?);
    let device = prompt.device.as_ref().map(DeviceId::as_str);
    let disposition = serde_json::to_string(&prompt.disposition)?;
    let logged = prompt.logged.map(seq_column);
    tx.prepare_cached(
        "UPDATE scheduled_prompts SET revision = ?, prompt = ?, source = ?, device = ?,
             compaction = ?, disposition = ?, logged = ?
         WHERE session_id = ? AND id = ?",
    )?
    .execute(params![
        prompt.revision,
        written,
        from,
        device,
        compaction,
        disposition,
        logged,
        chat.as_str(),
        prompt.id.as_str()
    ])?;
    Ok(())
}

/// Only an unanswered handoff still needs its contents. The receipt keeps retries from sending it twice.
pub(super) fn settle_prompt(tx: &Transaction<'_>, chat: &ChatId, prompt: &PromptRecord) -> Result<(), StoreError> {
    let disposition = serde_json::to_string(&prompt.disposition)?;
    let query = match prompt.disposition {
        Disposition::Queued
        | Disposition::Pending
        | Disposition::Ended { how: Ending::Withdrawn(Attempt::Unknown) } => {
            "UPDATE scheduled_prompts SET disposition = ? WHERE session_id = ? AND id = ?"
        }
        Disposition::Delivered | Disposition::Ended { .. } => {
            "UPDATE scheduled_prompts SET disposition = ?, prompt = NULL, source = NULL, compaction = NULL,
                  device = CASE WHEN logged IS NOT NULL THEN device END WHERE session_id = ? AND id = ?"
        }
    };
    tx.prepare_cached(query)?.execute([&disposition, chat.as_str(), prompt.id.as_str()])?;
    Ok(())
}

/// With the mode its next run is to be in.
pub(super) fn read_conversation(
    tx: &Transaction<'_>,
    chat: &ChatId,
) -> Result<(Conversation, ApprovalMode), StoreError> {
    let c = ConversationColumns::at(0);
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", ConversationColumns::LIST);
    let read = |row: &Row<'_>| {
        let id = row.at::<Option<String>>(c.agent_session_id)?.map(Into::into);
        let conversation = Conversation { agent: text_at(row, c.agent)?, id, opened: row.at(c.agent_opened)? };
        Ok((conversation, required_json_at(row, c.mode)?))
    };
    Ok(tx.prepare_cached(&query)?.query_row([chat.as_str()], read)?)
}

fn read_interaction(tx: &Transaction<'_>, chat: &ChatId) -> Result<Interaction, StoreError> {
    let query = "SELECT conversation FROM chats WHERE id = ?";
    let device = tx.prepare_cached(query)?.query_row([chat.as_str()], |row| json_at(row, OneValue))?;
    Ok(device.map_or(Interaction::Typing, |device| Interaction::Conversation { device }))
}

/// Whether the workspace waits to hear if it can be archived, which can still leave it as it was.
pub(super) fn archive_undecided(tx: &Transaction<'_>, chat: &ChatId) -> Result<bool, StoreError> {
    let query = "SELECT w.status = ? FROM chats c JOIN workspaces w ON c.workspace_id = w.id WHERE c.id = ?";
    let archiving: bool = tx
        .prepare_cached(query)?
        .query_row(params![text_of(&WorkspaceStatus::Archiving), chat.as_str()], OneValue::read)?;
    Ok(archiving && read_hold(tx, chat)? == Some(Hold::WorkspaceUnavailable))
}

/// A workspace whose setup hasn't started has none to wait for, as far as its record says.
pub(super) fn read_hold(tx: &Transaction<'_>, chat: &ChatId) -> Result<Option<Hold>, StoreError> {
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
    let (workspace, closed, status, setup) = tx.prepare_cached(&query)?.query_row([chat.as_str()], read)?;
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
