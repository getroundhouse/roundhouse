use protocol::model::{Session, SessionId, SessionStatus, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::lifecycle::work_in;
use super::proposals::pending_in_workspace;
use super::scheduling::prompt_waits_in;
use super::sessions::sessions_on;
use super::workspaces::workspace_on;
use super::{OneValue, Saved, Store, StoreError, lock};
use crate::lifecycle::{Input, Work};

/// What came of a request to archive once the turn that asked had succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ArchiveAfterTurn {
    Claimed(WorkspaceId),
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

    /// Once the turn has ended, what it asked for has begun or been refused.
    pub(crate) fn cancel_archive_request(&self, caller: &Session) -> Result<Saved, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let withdrawn = tx.execute(
            "DELETE FROM archives_after_turn WHERE workspace_id = ? AND session_id = ?",
            params![caller.workspace_id.as_str(), caller.id.as_str()],
        )?;
        if withdrawn == 0 {
            return Err(StoreError::ArchiveBlocked("this chat has no request to archive waiting"));
        }
        let saved = Saved::Workspace(caller.workspace_id.clone());
        self.commit_rpc(tx, || saved.clone())?;
        Ok(saved)
    }

    /// Call it in the commit that saves the turn's successful end, after the chat's schedule is written.
    pub(super) fn claim_after_turn(
        &self,
        tx: &Transaction<'_>,
        chat: &SessionId,
    ) -> Result<Option<ArchiveAfterTurn>, StoreError> {
        let asked = tx
            .query_row(
                "DELETE FROM archives_after_turn WHERE session_id = ? RETURNING workspace_id",
                [chat.as_str()],
                OneValue::read::<String>,
            )
            .optional()?;
        let Some(id) = asked.map(WorkspaceId::from) else { return Ok(None) };
        if let Some(reason) = blocked(tx, &workspace_on(tx, &id)?, None)? {
            return Ok(Some(ArchiveAfterTurn::Blocked(reason)));
        }
        Ok(self.advance_on(tx, &id, Input::Archive, None)?.map(|_| ArchiveAfterTurn::Claimed(id)))
    }
}

/// Only the turn asking may still be working at the time of the call. By the time the reply is saved
/// every chat must be free, including that one.
fn blocked(
    tx: &Transaction<'_>,
    workspace: &Workspace,
    asking: Option<&Session>,
) -> Result<Option<&'static str>, StoreError> {
    if workspace.setup == SetupStatus::Running {
        return Ok(Some("workspace setup is still running"));
    }
    if super::starts::pending_on(tx, &workspace.id)?.is_some() {
        return Ok(Some("the workspace's first prompt is waiting to be queued"));
    }
    if let Some(caller) = asking
        && !sessions_on(tx, &workspace.id)?.iter().any(|s| {
            s.id == caller.id
                && s.is_open()
                && s.status == SessionStatus::Running
                && s.reply_seq == caller.reply_seq
                && s.turn_started_at_ms == caller.turn_started_at_ms
        })
    {
        return Ok(Some("this chat must be working on the turn that asked to archive"));
    }
    if prompt_waits_in(tx, &workspace.id)? {
        return Ok(Some("a prompt is waiting in this workspace"));
    }
    for (chat, work) in work_in(tx, &workspace.id)? {
        match work {
            Work::Turn if asking.is_some_and(|caller| caller.id == chat) => {}
            // The claim checks which agents can be asked before it closes anything.
            Work::Unknown => {}
            Work::Prompt => return Ok(Some("a prompt is waiting in this workspace")),
            Work::Follow => return Ok(Some("a chat in this workspace is still following something")),
            Work::Turn | Work::Approval | Work::Background => {
                return Ok(Some("a chat in this workspace still has work in progress"));
            }
        }
    }
    if pending_in_workspace(tx, &workspace.id)? {
        return Ok(Some("a proposal in this workspace is waiting for an answer"));
    }
    Ok(None)
}

pub(super) fn cancel_for_chat(tx: &Connection, id: &SessionId) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM archives_after_turn WHERE session_id = ?", [id.as_str()])?;
    Ok(())
}
