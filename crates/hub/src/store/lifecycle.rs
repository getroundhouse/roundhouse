use std::collections::HashSet;

use protocol::client::workspaces::{RunningSetup, WorkspaceDetail};
use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ChatId, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker::executions::Foreground;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::events::insert_scheduled;
use super::scheduling::{Commit, read_schedule};
use super::workspaces::{start_move_on, workspace_on};
use super::{Ended, Judged, Move, OneValue, Store, StoreError, WorkspaceFact, lock};
use crate::lifecycle::{Change, Chats, Evidence, Input, Progress, View, Work};
use crate::scheduling::ScheduleControl;

fn read(tx: &Connection, id: &WorkspaceId) -> Result<View, StoreError> {
    let workspace = workspace_on(tx, id)?;
    Ok(View { status: workspace.status, setup: workspace.setup, progress: progress(tx, id)? })
}

fn progress(tx: &Connection, id: &WorkspaceId) -> Result<Progress, StoreError> {
    let progress = tx
        .query_row(
            "SELECT progress FROM workspace_progress WHERE workspace_id = ?",
            [id.as_str()],
            OneValue::read::<String>,
        )
        .optional()?;
    Ok(progress.map(|text| serde_json::from_str(&text)).transpose()?.unwrap_or_default())
}

/// Counts every agent as one that can't be asked.
pub(super) fn work_in(tx: &Transaction<'_>, id: &WorkspaceId) -> Result<Vec<(ChatId, Work)>, StoreError> {
    Ok(inspect(tx, id, None)?.at_risk)
}

pub(super) fn stopping(tx: &Connection, id: &WorkspaceId) -> Result<bool, StoreError> {
    Ok(read(tx, id)?.stopping())
}

/// Says it once in each chat, since every prompt after the first would say the same.
pub(super) fn warn_if_setup_failed(tx: &Commit<'_>, chat: &ChatId, now: i64) -> Result<(), StoreError> {
    let warning = protocol::event::SETUP_WARNING;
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
    pub(crate) fn workspace_detail(&self, id: &WorkspaceId) -> Result<WorkspaceDetail, StoreError> {
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        let workspace = workspace_on(&tx, id)?;
        let running_setup =
            if workspace.setup == SetupStatus::Running { progress(&tx, id)?.running_setup() } else { None };
        Ok(WorkspaceDetail { running_setup, ..workspace.into() })
    }

    pub(crate) fn running_setup(&self, id: &WorkspaceId) -> Result<Option<RunningSetup>, StoreError> {
        Ok(progress(&lock(&self.reader), id)?.running_setup())
    }

    pub(crate) fn chats_to_stop(&self, workspace: &WorkspaceId) -> Result<Vec<ChatId>, StoreError> {
        archive_chats(&lock(&self.reader), workspace)
    }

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
        fresh: Option<&HashSet<ChatId>>,
    ) -> Result<Option<Change>, StoreError> {
        let Some(change) = self.transaction(|tx| self.advance_on(tx, id, input, fresh))? else { return Ok(None) };
        if change.setup_changed {
            self.workspace_changed(id, WorkspaceFact::Setup);
        }
        if change.announce {
            self.workspace_changed(id, WorkspaceFact::Label);
        }
        Ok(Some(change))
    }

    /// For a write that has to claim the workspace in its own commit.
    pub(super) fn advance_on(
        &self,
        tx: &Transaction<'_>,
        id: &WorkspaceId,
        input: Input,
        fresh: Option<&HashSet<ChatId>>,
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
        let setup_changed = before.progress.running_setup() != view.progress.running_setup();
        Ok(Some(Change { view, announce, setup_changed, warning, news }))
    }

    /// What archiving would stop in the workspace now. A claim checks again.
    pub(crate) fn work_at_risk(
        &self,
        id: &WorkspaceId,
        fresh: &HashSet<ChatId>,
    ) -> Result<Vec<(ChatId, Work)>, StoreError> {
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

// Archive must also settle dormant follows and pause delivery in chats with a saved
// schedule. A chat created without any work has nothing to stop.
fn archive_chats(conn: &Connection, workspace: &WorkspaceId) -> Result<Vec<ChatId>, StoreError> {
    let query = format!(
        "SELECT c.id FROM chats c WHERE c.workspace_id = ? AND (
            {} OR EXISTS (SELECT 1 FROM scheduled_sessions s WHERE s.session_id = c.id
                          AND json_extract(s.control, '$.state') != 'stopped')
            OR EXISTS (SELECT 1 FROM follows f WHERE f.session_id = c.id AND f.ended_at_ms IS NULL)
            OR json_array_length(c.open_approvals) > 0)
         ORDER BY c.created_at_ms, c.id",
        super::scheduling::unfinished("c.id")
    );
    let mut ids = conn.prepare_cached(&query)?;
    let rows = ids.query_map([workspace.as_str()], OneValue::read::<String>)?;
    Ok(rows.map(|row| row.map(Into::into)).collect::<rusqlite::Result<_>>()?)
}

fn inspect(
    tx: &Transaction<'_>,
    workspace: &WorkspaceId,
    fresh: Option<&HashSet<ChatId>>,
) -> Result<Chats, StoreError> {
    let mut chats = Chats::default();
    for id in archive_chats(tx, workspace)? {
        let following = !super::follows::open_follows_on(tx, "session_id = ?", [id.as_str()])?.is_empty();
        let saved = read_schedule(tx, &id)?;
        let mut risks = |work| chats.at_risk.push((id.clone(), work));
        let pending = saved.has_pending();
        let has_agent = saved.run().is_some();
        let foreground = saved.execution.as_ref().map_or(Foreground::Idle, |e| e.foreground.clone());
        let tasks = saved.execution.as_ref().is_some_and(|e| !e.tasks.is_empty());
        let stopping = matches!(saved.control, ScheduleControl::Stopping { .. });
        if !saved.undecided.is_empty() || saved.awaits_approval() {
            risks(Work::Approval);
        } else if stopping || saved.launch.is_some() || has_agent && foreground != Foreground::Idle {
            // The worker can still be waiting for an answer the hub has given.
            risks(Work::Turn);
        }
        if tasks {
            risks(Work::Background);
        }
        if following {
            risks(Work::Follow);
        }
        if pending || saved.handoff.is_some() {
            risks(Work::Prompt);
        }
        if has_agent && fresh.is_none_or(|known| !known.contains(&id)) {
            risks(Work::Unknown);
        }
        chats.unsettled |= has_agent
            || foreground != Foreground::Idle
            || tasks
            || pending
            || saved.handoff.is_some()
            || saved.launch.is_some()
            || following
            || saved.control != ScheduleControl::Stopped;
    }
    Ok(chats)
}
