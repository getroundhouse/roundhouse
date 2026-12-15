//! A request lasts only for the calling turn. Recording another prompt cancels it, even if the agent takes
//! that prompt in the same turn. Recording a successful reply claims the workspace before releasing the writer.

use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{Session, SessionId, SessionStatus, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::{Connection, OptionalExtension, params};

use super::proposals::pending_in_workspace;
use super::sessions::sessions_on;
use super::workspaces::{start_move_on, workspace_on};
use super::{Move, OneValue, Saved, SessionChange, Store, StoreError, TurnEdge, lock};

pub(crate) enum ArchiveAfterTurn {
    Started(Box<Workspace>),
    Blocked(&'static str),
}

impl Store {
    /// Save the receipt with the request. A retry after a prompt or a restore must never arm another turn.
    pub(crate) fn request_archive(&self, caller: &Session) -> Result<Saved, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let workspace = workspace_on(&tx, &caller.workspace_id)?;
        if workspace.status != WorkspaceStatus::Ready || workspace.path.is_none() {
            return Err(StoreError::ArchiveBlocked("the workspace isn't ready"));
        }
        if let Some(reason) = blocked(&tx, &workspace, Some(caller))? {
            return Err(StoreError::ArchiveBlocked(reason));
        }
        tx.execute(
            "INSERT INTO archives_after_turn (workspace_id, session_id) VALUES (?, ?)
             ON CONFLICT(workspace_id) DO NOTHING",
            params![workspace.id.as_str(), caller.id.as_str()],
        )?;
        let saved = Saved::ArchiveAfterTurn(workspace.id);
        self.commit_rpc(tx, || saved.clone())?;
        Ok(saved)
    }
}

/// Only the turn asking may still be working at the time of the call. By the time the reply is saved
/// every chat must be free, including that one.
fn blocked(
    tx: &Connection,
    workspace: &Workspace,
    asking: Option<&Session>,
) -> Result<Option<&'static str>, StoreError> {
    if workspace.setup == SetupStatus::Running {
        return Ok(Some("workspace setup is still running"));
    }
    if super::starts::pending_on(tx, &workspace.id)?.is_some() {
        return Ok(Some("the workspace's first prompt is waiting to be queued"));
    }
    let chats = sessions_on(tx, &workspace.id)?;
    if let Some(caller) = asking
        && !chats.iter().any(|s| {
            s.id == caller.id
                && s.is_open()
                && s.status == SessionStatus::Running
                && !s.queue_held
                && s.reply_seq == caller.reply_seq
                && s.turn_started_at_ms == caller.turn_started_at_ms
        })
    {
        return Ok(Some("this chat must be working on the turn that asked to archive"));
    }
    for chat in chats {
        if !chat.queued.is_empty() || chat.untaken.as_ref().is_none_or(|prompts| !prompts.is_empty()) {
            return Ok(Some("a prompt is waiting in this workspace"));
        }
        if !chat.follows.is_empty() {
            return Ok(Some("a chat in this workspace is still following something"));
        }
        if !chat.background_tasks.is_empty()
            || !chat.open_approvals.is_empty()
            || (chat.status.is_active() && asking.is_none_or(|s| s.id != chat.id))
        {
            return Ok(Some("a chat in this workspace still has work in progress"));
        }
    }
    if pending_in_workspace(tx, &workspace.id)? {
        return Ok(Some("a proposal in this workspace is waiting for an answer"));
    }
    Ok(None)
}

pub(super) fn cancel_for_prompt(tx: &Connection, id: &SessionId) -> Result<(), StoreError> {
    tx.execute(
        "DELETE FROM archives_after_turn WHERE workspace_id = (SELECT workspace_id FROM sessions WHERE id = ?)",
        [id.as_str()],
    )?;
    Ok(())
}

pub(super) fn cancel_for_chat(tx: &Connection, id: &SessionId) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM archives_after_turn WHERE session_id = ?", [id.as_str()])?;
    Ok(())
}

pub(super) enum Ending {
    Unchanged,
    Cancel,
    Finish,
}

impl Ending {
    pub(super) fn of(change: Option<&SessionChange>, body: &EventBody) -> Self {
        let Some(change) = change else { return Self::Unchanged };
        let Some(status) = &change.status else { return Self::Unchanged };
        match status.turn {
            TurnEdge::Ends(Some(TurnOutcome::Success))
                if change.stopped_by.is_none()
                    && matches!(body, EventBody::TurnEnded { only_compacted: false, request_failed: false, .. }) =>
            {
                Self::Finish
            }
            TurnEdge::Neither if status.status.in_turn() => Self::Unchanged,
            TurnEdge::Starts | TurnEdge::Ends(_) | TurnEdge::Neither => Self::Cancel,
        }
    }

    pub(super) fn apply(self, tx: &Connection, id: &SessionId) -> Result<Option<ArchiveAfterTurn>, StoreError> {
        match self {
            Self::Unchanged => return Ok(None),
            Self::Cancel => {
                cancel_for_chat(tx, id)?;
                return Ok(None);
            }
            Self::Finish => {}
        }
        let asked = tx
            .query_row(
                "DELETE FROM archives_after_turn WHERE session_id = ? RETURNING workspace_id",
                [id.as_str()],
                OneValue::read::<String>,
            )
            .optional()?;
        let Some(workspace) = asked else { return Ok(None) };
        let workspace = workspace_on(tx, &WorkspaceId::from(workspace))?;
        if let Some(reason) = blocked(tx, &workspace, None)? {
            return Ok(Some(ArchiveAfterTurn::Blocked(reason)));
        }
        Ok(start_move_on(tx, &workspace.id, Move::Archive)?.map(|w| ArchiveAfterTurn::Started(Box::new(w))))
    }
}
