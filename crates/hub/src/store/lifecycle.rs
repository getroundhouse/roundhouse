use std::collections::HashSet;

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{SessionId, SessionStatus, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker::sessions::Foreground;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::events::insert_scheduled;
use super::scheduling::{Commit, read_session};
use super::sessions::sessions_on;
use super::workspaces::{start_move_on, workspace_on};
use super::{Ended, Judged, Move, OneValue, Store, StoreError, lock};
use crate::lifecycle::{Change, Chats, Evidence, Input, Progress, View, Work};
use crate::scheduling::{Disposition, SessionControl};

fn read(tx: &Connection, id: &WorkspaceId) -> Result<View, StoreError> {
    let workspace = workspace_on(tx, id)?;
    let progress = tx
        .query_row(
            "SELECT progress FROM workspace_progress WHERE workspace_id = ?",
            [id.as_str()],
            OneValue::read::<String>,
        )
        .optional()?;
    let progress: Progress = progress.map(|text| serde_json::from_str(&text)).transpose()?.unwrap_or_default();
    Ok(View { status: workspace.status, setup: workspace.setup, progress })
}

/// Counts every agent as one that can't be asked.
pub(super) fn work_in(tx: &Transaction<'_>, id: &WorkspaceId) -> Result<Vec<(SessionId, Work)>, StoreError> {
    Ok(inspect(tx, id, None)?.at_risk)
}

pub(super) fn stopping(tx: &Connection, id: &WorkspaceId) -> Result<bool, StoreError> {
    Ok(read(tx, id)?.stopping())
}

/// Says it once in each chat, since every prompt after the first would say the same.
pub(super) fn warn_if_setup_failed(tx: &Commit<'_>, chat: &SessionId, now: i64) -> Result<(), StoreError> {
    let warning = "This workspace's setup didn't finish, so the agent may find things missing.";
    let failed = "SELECT 1 FROM chats c JOIN workspaces w ON w.id = c.workspace_id
         WHERE c.id = ?1 AND json_extract(w.setup, '$.state') = 'failed' AND NOT EXISTS (
             SELECT 1 FROM events WHERE session_id = ?1 AND kind = 'notice' AND json_extract(body, '$.message') = ?2)";
    if tx.prepare_cached(failed)?.exists(params![chat.as_str(), warning])? {
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: warning.into(), subagent: None };
        insert_scheduled(tx, chat, now, None, &notice, None)?;
    }
    Ok(())
}

impl Store {
    pub(crate) fn lifecycle(&self, id: &WorkspaceId) -> Result<View, StoreError> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        read(&tx, id)
    }

    /// Check the claim and the chat records in the same commit as the new phase.
    pub(crate) fn advance_workspace(
        &self,
        id: &WorkspaceId,
        input: Input,
        fresh: Option<&HashSet<SessionId>>,
    ) -> Result<Option<Change>, StoreError> {
        self.transaction(|tx| self.advance_on(tx, id, input, fresh))
    }

    /// For a write that has to claim the workspace in its own commit.
    pub(super) fn advance_on(
        &self,
        tx: &Transaction<'_>,
        id: &WorkspaceId,
        input: Input,
        fresh: Option<&HashSet<SessionId>>,
    ) -> Result<Option<Change>, StoreError> {
        let before = read(tx, id)?;
        let chats = match input {
            Input::RecheckChats | Input::Observed(_, Evidence::Inspected { .. } | Evidence::Drained) => {
                inspect(tx, id, fresh)?
            }
            Input::StartSetup
            | Input::SkipSetup(_)
            | Input::SetupEnded(..)
            | Input::Archive
            | Input::ArchiveAnyway
            | Input::Restore
            | Input::Refresh
            | Input::Observed(..) => Chats::default(),
        };
        let Some((view, warning)) = before.decide(input, chats) else { return Ok(None) };
        let mut news = Judged::default();
        if view.status != before.status {
            let moving = if matches!(before.status, WorkspaceStatus::Ready | WorkspaceStatus::Archiving) {
                Move::Archive
            } else {
                Move::Restore
            };
            if view.status == moving.during() {
                if start_move_on(tx, id, moving)?.is_none() {
                    return Ok(None);
                }
            } else {
                let ended = if view.status == moving.after() { Ended::Done } else { Ended::PutBack };
                news = self.end_move_on(tx, id, moving, ended)?;
            }
        }
        if view.setup != before.setup {
            tx.execute(
                "UPDATE workspaces SET setup = ? WHERE id = ?",
                params![serde_json::to_string(&view.setup)?, id.as_str()],
            )?;
        }
        tx.execute(
            "INSERT INTO workspace_progress (workspace_id, progress) VALUES (?, ?)
                 ON CONFLICT(workspace_id) DO UPDATE SET progress = excluded.progress",
            params![id.as_str(), serde_json::to_string(&view.progress)?],
        )?;
        let announce = matches!(input, Input::Refresh) || view.status != before.status || view.setup != before.setup;
        Ok(Some(Change { view, announce, warning, news }))
    }

    /// What archiving would stop in the workspace now. A claim checks again.
    pub(crate) fn work_at_risk(
        &self,
        id: &WorkspaceId,
        fresh: &HashSet<SessionId>,
    ) -> Result<Vec<(SessionId, Work)>, StoreError> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        Ok(inspect(&tx, id, Some(fresh))?.at_risk)
    }

    /// Those an earlier hub left being archived, restored or set up.
    pub(crate) fn unfinished_workspaces(&self) -> Result<Vec<WorkspaceId>, StoreError> {
        let unfinished = |w: &Workspace| {
            matches!(w.status, WorkspaceStatus::Archiving | WorkspaceStatus::Restoring)
                || w.setup == SetupStatus::Running && w.status == WorkspaceStatus::Ready
        };
        Ok(self.list_workspaces(true)?.into_iter().filter(unfinished).map(|w| w.id).collect())
    }
}

fn inspect(
    tx: &Transaction<'_>,
    workspace: &WorkspaceId,
    fresh: Option<&HashSet<SessionId>>,
) -> Result<Chats, StoreError> {
    let mut chats = Chats::default();
    for chat in sessions_on(tx, workspace)? {
        let saved = read_session(tx, &chat.id)?;
        let mut risks = |work| chats.at_risk.push((chat.id.clone(), work));
        let pending = saved.queue.iter().any(|p| p.disposition == Disposition::Pending);
        let has_agent = saved.execution.as_ref().is_some_and(|e| e.run.is_some());
        let foreground = saved.execution.as_ref().map_or(Foreground::Idle, |e| e.foreground.clone());
        let tasks = saved.execution.as_ref().is_some_and(|e| !e.tasks.is_empty());
        let stopping = matches!(saved.control, SessionControl::Stopping { .. });
        if chat.status == SessionStatus::WaitingApproval || !chat.open_approvals.is_empty() {
            risks(Work::Approval);
        } else if stopping
            || saved.launch.is_some()
            || (foreground != Foreground::Idle && saved.ended.is_none())
            || matches!(foreground, Foreground::WaitingApproval { .. })
        {
            // The worker can still be waiting for an answer the hub has given.
            risks(Work::Turn);
        }
        if tasks || !chat.background_tasks.is_empty() {
            risks(Work::Background);
        }
        if !chat.follows.is_empty() {
            risks(Work::Follow);
        }
        if pending || saved.handoff.is_some() {
            risks(Work::Prompt);
        }
        if has_agent && fresh.is_none_or(|known| !known.contains(&chat.id)) {
            risks(Work::Unknown);
        }
        chats.unsettled |= has_agent
            || foreground != Foreground::Idle
            || tasks
            || pending
            || saved.handoff.is_some()
            || saved.launch.is_some()
            || !chat.follows.is_empty()
            || saved.control != SessionControl::Stopped;
    }
    Ok(chats)
}
