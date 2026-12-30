//! What the hub writes as it carries an agent's start on once its workspace is ready: the chat it found or made, and
//! then the prompt sent there, from the asking chat. Each finds the start the follow `follow` is of, so nothing is
//! written once it's gone, as when the person archived the workspace meanwhile.

use protocol::model::{ChatId, FollowId, Title, TitleSource, WorkspaceId};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{OptionalExtension, params};

use super::super::attachments::{AddedBy, add_on};
use super::super::chats::{chat_on, workspace_of};
use super::super::scheduling::submit_on;
use super::super::titles::decisions::supplied;
use super::super::titles::{Retitle, TitleTarget};
use super::super::{Chat, Fact, Judged, MadeByRequest, OneValue, Store, StoreError, lock, text_of};
use super::pending::{PendingStart, pending_on, set_pending_on};
use crate::scheduling::{Submission, Timing};

impl Store {
    /// The workspace's start, while its prompt hasn't been sent.
    pub fn pending_start(&self, workspace: &WorkspaceId) -> Result<Option<PendingStart>, StoreError> {
        pending_on(&lock(&self.reader), workspace)
    }

    /// Each ready workspace with a start, as a hub that stopped partway leaves it, oldest first.
    pub fn ready_starts(&self) -> Result<Vec<WorkspaceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare(
            "SELECT id FROM workspaces WHERE start IS NOT NULL AND status = 'ready' ORDER BY created_at_ms, id",
        )?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(WorkspaceId::from)).collect::<Result<_, _>>()?)
    }

    /// Keeps `chat` as the chat of `workspace`'s start, started by whoever started the workspace, and returns it as
    /// it's kept now. `None`, writing nothing, once the start has gone.
    pub(crate) fn start_chat_made(
        &self,
        workspace: &WorkspaceId,
        follow: &FollowId,
        id: &ChatId,
    ) -> Result<Option<Chat>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let Some(mut start) = pending_on(&tx, workspace)?.filter(|start| start.follow == *follow) else {
            return Ok(None);
        };
        if let Some(kept) = start.chat {
            return chat_on(&tx, &kept).map(Some);
        }
        super::super::queue::check_prompt_target(&tx, id)?;
        let chat = chat_on(&tx, id)?;
        if chat.workspace_id != *workspace || chat.started_by != protocol::model::StartedBy::Person {
            return Err(StoreError::NotFound { kind: "available chat", id: id.to_string() });
        }
        require_agent(&tx, id, &start)?;
        let caller = if start.follow_chat { follow_started_chat(&tx, follow, id, self.clock.now_ms())? } else { None };
        start.chat = Some(id.clone());
        tx.execute(
            "UPDATE chats SET started_by = (SELECT started_by FROM workspaces WHERE id = ?1) WHERE id = ?2",
            params![workspace.as_str(), id.as_str()],
        )?;
        let chat = if let Some(title) = &start.initial_title {
            // A client can have opened and named the first chat while setup was running.
            let empty = Retitle::Regenerated { over: None, set: TitleSource::FirstLine };
            let target = TitleTarget::Chat(id.clone());
            let edit = target.write(&tx, &Title::stored(title.clone()), empty, Chat::from_row)?;
            if !edit.changed {
                start.initial_title = None;
            }
            edit.record
        } else {
            chat_on(&tx, id)?
        };
        set_pending_on(&tx, workspace, Some(&start))?;
        tx.commit()?;
        if let Some((caller, workspace)) = caller {
            self.chat_changed(&caller, &workspace, &[Fact::Follows]);
        }
        self.starts_changed(&chat.started_by);
        let titled = start.initial_title.is_some();
        let facts: &[Fact] = if titled { &[Fact::Record, Fact::Title] } else { &[Fact::Record] };
        self.chat_changed(&chat.id, workspace, facts);
        Ok(Some(chat))
    }

    /// Sends the prompt of `workspace`'s start to its chat, from the chat that asked for it, with its files recorded as
    /// the chat's, and clears the start, in one commit, whether or not that chat still follows it. The hub has written
    /// their bytes into the chat's folder first. `false`, writing nothing, once the start has gone, or before its chat
    /// is kept.
    pub fn send_start_prompt(&self, workspace: &WorkspaceId, follow: &FollowId) -> Result<(bool, Judged), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let Some(start) = pending_on(&tx, workspace)?.filter(|start| start.follow == *follow) else {
            return Ok((false, Judged::default()));
        };
        let Some(chat) = &start.chat else { return Ok((false, Judged::default())) };
        require_agent(&tx, chat, &start)?;
        let prompt = start.prompt_id();
        let PendingStart { prompt: text, files, .. } = start;
        let asking = tx
            .query_row("SELECT session_id FROM follows WHERE id = ?", [follow.as_str()], OneValue::read::<String>)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "follow", id: follow.to_string() })?;
        let at_ms = self.clock.now_ms();
        for file in &files {
            add_on(&tx, chat, file, AddedBy::Client, at_ms)?;
        }
        let text = Prompt::carrying(text, files.into_iter().map(|file| file.id).collect());
        let submission = Submission::new(prompt, text, PromptFrom::Chat { chat: asking.into() }, Timing::Now);
        let title = start.initial_title.map(|name| supplied(start.agent, Title::stored(name), true));
        submit_on(&tx, chat, at_ms, &submission, title)?;
        set_pending_on(&tx, workspace, None)?;
        tx.commit()?;
        let mut judged = Judged::default();
        judged.chats.insert(chat.clone(), workspace.clone());
        judged.files.starts.push(workspace.clone());
        Ok((true, judged))
    }
}

/// The agent can change between claiming a chat and committing its prompt, including across restart.
fn require_agent(tx: &rusqlite::Connection, id: &ChatId, start: &PendingStart) -> Result<(), StoreError> {
    let matches = tx.query_row(
        "SELECT agent=? FROM chat_execution WHERE chat_id=?",
        params![text_of(&start.agent), id.as_str()],
        OneValue::read::<bool>,
    )?;
    if !matches {
        return Err(StoreError::NotFound { kind: "chat with the requested agent", id: id.to_string() });
    }
    Ok(())
}

/// Stopping the startup report leaves the request to follow the chat in place.
/// A closed caller can no longer follow, but its workspace still starts.
fn follow_started_chat(
    tx: &rusqlite::Connection,
    start: &FollowId,
    target: &ChatId,
    at_ms: i64,
) -> Result<Option<(ChatId, WorkspaceId)>, StoreError> {
    let source = tx
        .query_row(
            "SELECT f.session_id FROM follows f JOIN chats s ON s.id=f.session_id
         JOIN workspaces w ON w.id=s.workspace_id WHERE f.id=? AND s.closed_at_ms IS NULL AND w.status='ready'",
            [start.as_str()],
            OneValue::read::<String>,
        )
        .optional()?;
    let Some(source) = source.map(ChatId::from) else { return Ok(None) };
    super::super::queue::check_prompt_target(tx, target)?;
    let id = super::super::follows::ensure_on(tx, &source, target, at_ms)?;
    tx.execute(
        "UPDATE follows SET told=json_set(told,'$.chat_follow_id',?) WHERE id=?",
        params![id.as_str(), start.as_str()],
    )?;
    let workspace = workspace_of(tx, &source)?;
    Ok(Some((source, workspace)))
}
