//! Read the last committed work without opening a scheduler or decoding queued files.
use hub_scheduling::ScheduleControl;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{TaskKind, TurnOutcome};
use protocol::model::{AgentKind, ChatId, OpenApproval, WorkspaceId};
use protocol::worker::executions::Execution;
use rusqlite::{Connection, OptionalExtension, Row};

use super::super::chats::{Chat, ChatColumns};
use super::super::made::MadeByRequest;
use super::super::{
    ByColumn, Columns, Store, StoreError, columns, json_at, lock, maybe_text_at, required_json_at, text_at,
};
use super::rows::read_queue;

pub(in crate::store) const SOURCE: &str = "FROM chats c JOIN chat_execution a ON a.chat_id=c.id
                     LEFT JOIN scheduled_sessions s ON s.session_id=c.id";

pub(crate) struct Activity {
    pub agent: AgentKind,
    pub control: ScheduleControl,
    pub execution: Option<Execution>,
    pub approvals: Vec<OpenApproval>,
    pub reply: Option<TurnOutcome>,
    pub needs_account: bool,
    pub started: Option<i64>,
    pub queued: usize,
    pub phase: Phase,
}

columns! {
    pub(in crate::store) struct ActivityColumns {
        agent = "a.agent", needs_an_account = "a.needs_an_account",
        reply_outcome = "c.reply_outcome", turn_started_at_ms = "c.turn_started_at_ms",
        open_approvals = "c.open_approvals", control = "s.control", execution = "s.execution",
        answered = "coalesce(json_array_length(s.answered), 0) > 0",
        queued = "(SELECT count(*) FROM scheduled_prompts WHERE session_id=c.id AND json_extract(disposition,'$.state')='queued')",
        pending = "EXISTS(SELECT 1 FROM scheduled_prompts WHERE session_id=c.id AND json_extract(disposition,'$.state')='pending')"
    }
}

impl Activity {
    pub(in crate::store) fn read(conn: &Connection, id: &ChatId) -> Result<Self, StoreError> {
        let query = format!("SELECT {} {SOURCE} WHERE c.id=?", ActivityColumns::LIST);
        conn.prepare_cached(&query)?
            .query_row([id.as_str()], |row| Self::from_row(row, 0))
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
    }

    pub(in crate::store) fn from_row(row: &Row<'_>, offset: usize) -> rusqlite::Result<Self> {
        let c = ActivityColumns::at(offset);
        let control = json_at::<ScheduleControl>(row, c.control)?.unwrap_or_default();
        let execution = json_at(row, c.execution)?;
        let approvals: Vec<OpenApproval> = required_json_at(row, c.open_approvals)?;
        let status = control.status(
            execution.as_ref(),
            row.at(c.pending)?,
            row.at(c.answered)?,
            approvals.iter().map(|a| &a.approval_id),
        );
        let phase = Phase::of(&status, &control, execution.as_ref());
        Ok(Self {
            agent: text_at(row, c.agent)?,
            control,
            execution,
            approvals,
            reply: maybe_text_at(row, c.reply_outcome)?,
            needs_account: row.at(c.needs_an_account)?,
            started: row.at(c.turn_started_at_ms)?,
            queued: row.at(c.queued)?,
            phase,
        })
    }

    pub(crate) fn held(&self) -> bool {
        self.queued > 0 && self.control != ScheduleControl::Active
    }

    pub(crate) fn background(&self) -> Vec<TaskKind> {
        self.execution.iter().flat_map(|e| e.tasks.iter().map(|task| task.kind)).collect()
    }

    pub(crate) fn stopped_short(&self) -> bool {
        match self.phase {
            Phase::Interrupted => true,
            Phase::Idle | Phase::Background => self.reply == Some(TurnOutcome::Error),
            Phase::Running | Phase::WaitingApproval => false,
        }
    }
}

impl Phase {
    pub(super) fn saved(saved: &crate::scheduling::SavedSchedule) -> Self {
        Self::of(&saved.status(), &saved.control, saved.execution.as_ref())
    }

    fn of(status: &ChatStatus, control: &ScheduleControl, execution: Option<&Execution>) -> Self {
        match status {
            ChatStatus::Stopping(true) => Self::Interrupted,
            ChatStatus::Stopping(false) | ChatStatus::Starting | ChatStatus::Preparing | ChatStatus::Working => {
                Self::Running
            }
            ChatStatus::WaitingApproval => Self::WaitingApproval,
            ChatStatus::Failed if matches!(control, ScheduleControl::Failed { why } if why.interrupted()) => {
                Self::Interrupted
            }
            ChatStatus::Idle | ChatStatus::Failed if execution.is_some_and(|e| !e.tasks.is_empty()) => Self::Background,
            ChatStatus::Stopped | ChatStatus::Idle | ChatStatus::Failed => Self::Idle,
        }
    }
}

/// A projection of committed work. The schedule and worker never take decisions from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Idle,
    Running,
    WaitingApproval,
    Background,
    Interrupted,
}

impl Store {
    pub(crate) fn chat_activities(&self, workspace: &WorkspaceId) -> Result<Vec<(Chat, Activity)>, StoreError> {
        let query = format!(
            "SELECT {}, {} {SOURCE} WHERE c.workspace_id=? ORDER BY c.created_at_ms, c.id",
            ChatColumns::LIST,
            ActivityColumns::LIST
        );
        let reader = lock(&self.reader);
        let mut statement = reader.prepare_cached(&query)?;
        let rows = statement.query_map([workspace.as_str()], |row| {
            Ok((Chat::from_row(row)?, Activity::from_row(row, ChatColumns::COUNT)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn activity(&self, id: &ChatId) -> Result<Activity, StoreError> {
        Activity::read(&lock(&self.reader), id)
    }

    pub(crate) fn queued(&self, id: &ChatId) -> Result<Vec<hub_scheduling::PromptRecord>, StoreError> {
        let mut conn = lock(&self.reader);
        let queue = read_queue(&conn.transaction()?, id)?;
        Ok(queue.into_iter().filter(|p| p.disposition == hub_scheduling::Disposition::Queued).collect())
    }
}
