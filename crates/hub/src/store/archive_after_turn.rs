use protocol::model::{ChatId, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker::executions::TurnId;
use rusqlite::{OptionalExtension, Transaction, params};

use super::lifecycle::work_in;
use super::proposals::pending_in_workspace;
use super::scheduling::prompt_waits_in;
use super::workspaces::workspace_on;
use super::{OneValue, Saved, Store, StoreError, lock};
use crate::lifecycle::{Input, Work};

/// What came of a request to archive once the turn that asked had succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ArchiveAfterTurn {
    Claimed(WorkspaceId),
    Blocked(&'static str),
}

pub(super) fn take_archive_request(
    tx: &Transaction<'_>,
    chat: &ChatId,
    turn: TurnId,
) -> Result<Option<WorkspaceId>, StoreError> {
    let sql = "DELETE FROM archives_after_turn WHERE session_id = ? AND run = ? AND turn = ? RETURNING workspace_id";
    let key = params![chat.as_str(), turn.run.get().cast_signed(), turn.number.cast_signed()];
    Ok(tx.prepare_cached(sql)?.query_row(key, OneValue::read::<String>).optional()?.map(WorkspaceId::from))
}

impl Store {
    /// The original turn and the receipt are checked under the same writer lock.
    pub(crate) fn archive_request(&self, chat: &ChatId, turn: TurnId, cancel: bool) -> Result<Saved, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let saved = super::scheduling::read_schedule(&tx, chat)?;
        if saved.control != crate::scheduling::ScheduleControl::Active || !saved.admits(turn) {
            return Err(StoreError::ArchiveBlocked("the requesting turn is over"));
        }
        let id = super::chats::workspace_of(&tx, chat)?;
        let saved = if cancel {
            if take_archive_request(&tx, chat, turn)?.is_none() {
                return Err(StoreError::ArchiveBlocked("this chat has no request to archive waiting"));
            }
            Saved::Workspace(id)
        } else {
            let workspace = workspace_on(&tx, &id)?;
            if workspace.status != WorkspaceStatus::Ready || workspace.path.is_none() {
                return Err(StoreError::ArchiveBlocked("the workspace isn't ready"));
            }
            if let Some(reason) = blocked(&tx, &workspace, Some(chat))? {
                return Err(StoreError::ArchiveBlocked(reason));
            }
            tx.execute(
                "INSERT INTO archives_after_turn (workspace_id,session_id,run,turn) VALUES (?,?,?,?)
                ON CONFLICT(workspace_id) DO NOTHING",
                params![id.as_str(), chat.as_str(), turn.run.get().cast_signed(), turn.number.cast_signed()],
            )?;
            Saved::ArchiveAfterTurn(id)
        };
        self.commit_rpc(tx, || saved.clone())?;
        Ok(saved)
    }

    /// Call it in the commit that saves the turn's successful end, after the chat's schedule is written.
    pub(super) fn claim_after_turn(
        &self,
        tx: &Transaction<'_>,
        id: WorkspaceId,
    ) -> Result<Option<ArchiveAfterTurn>, StoreError> {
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
    asking: Option<&ChatId>,
) -> Result<Option<&'static str>, StoreError> {
    if workspace.setup == SetupStatus::Running {
        return Ok(Some("workspace setup is still running"));
    }
    if super::starts::pending_on(tx, &workspace.id)?.is_some() {
        return Ok(Some("the workspace's first prompt is waiting to be queued"));
    }
    if prompt_waits_in(tx, &workspace.id)? {
        return Ok(Some("a prompt is waiting in this workspace"));
    }
    for (chat, work) in work_in(tx, &workspace.id)? {
        match work {
            Work::Turn if asking.is_some_and(|caller| caller == &chat) => {}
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
