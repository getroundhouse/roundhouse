//! A message and the follow of its answer share a transaction, so the follow is open before the agent can answer.

use protocol::model::{
    ChatId, ChatNews, Follow, FollowEnd, FollowEnded, FollowId, FollowNews, FollowOf, ToldBy, WorkspaceId,
};
use rusqlite::{Connection, Transaction, params};

use super::super::queue::check_prompt_target;
use super::super::{Saved, Store, StoreError, lock};
use super::{Judged, Told, insert_on, open_follows_on};

impl Store {
    pub(crate) fn follow_chat(&self, caller: &ChatId, target: &ChatId) -> Result<Saved, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        check_prompt_target(&tx, target)?;
        let saved = Saved::Follow(ensure_on(&tx, caller, target, self.clock.now_ms())?);
        let workspace = super::super::chats::workspace_of(&tx, caller)?;
        self.commit_rpc(tx, || saved.clone())?;
        self.background_changed(caller);
        self.chat_list_changed(caller, &workspace);
        Ok(saved)
    }
}

pub(in crate::store) fn ensure_on(
    tx: &Connection,
    caller: &ChatId,
    target: &ChatId,
    at_ms: i64,
) -> Result<FollowId, StoreError> {
    let same = "kind = 'chat' AND followed = ? AND session_id = ?";
    if let Some((open, _)) = open_follows_on(tx, same, params![target.as_str(), caller.as_str()])?.pop() {
        return Ok(open.id);
    }
    let workspace_id = super::super::chats::workspace_of(tx, caller)?;
    let follow = Follow {
        id: uuid::Uuid::new_v4().to_string().into(),
        chat_id: caller.clone(),
        workspace_id,
        call: None,
        started_at_ms: at_ms,
        ended: None,
        told_by: ToldBy::Prompt,
        of: FollowOf::Chat { chat: target.clone() },
    };
    insert_on(tx, &follow, &Told::default(), None)?;
    Ok(follow.id)
}

/// Only events with a recipient pay for reading the target's tasks or preparing a preview.
pub(in crate::store) fn inform_on(
    tx: &Transaction<'_>,
    chat: &ChatId,
    at_ms: i64,
    event: impl FnOnce() -> Result<ChatNews, StoreError>,
) -> Result<Judged, StoreError> {
    let mut judged = Judged::default();
    let open = open_follows_on(tx, "kind='chat' AND followed=?", [chat.as_str()])?;
    if open.is_empty() {
        return Ok(judged);
    }
    let news = FollowNews::Chat { chat: chat.clone(), event: Box::new(event()?) };
    for (follow, mut told) in open {
        judged.tell_on(tx, &follow, &mut told, vec![news.clone()], at_ms)?;
    }
    Ok(judged)
}

pub(in crate::store) fn closed_on(tx: &Transaction<'_>, id: &ChatId, at_ms: i64) -> Result<Judged, StoreError> {
    let open = open_follows_on(tx, "kind='chat' AND followed=?", [id.as_str()])?;
    Judged::end_open_on(tx, open, FollowEnded { at_ms, how: FollowEnd::ChatClosed })
}

pub(in crate::store) fn archived_on(tx: &Transaction<'_>, id: &WorkspaceId, at_ms: i64) -> Result<Judged, StoreError> {
    let open =
        open_follows_on(tx, "kind='chat' AND followed IN (SELECT id FROM chats WHERE workspace_id=?)", [id.as_str()])?;
    Judged::end_open_on(tx, open, FollowEnded { at_ms, how: FollowEnd::WorkspaceArchived })
}

pub(in crate::store) fn preview(text: &str) -> (String, Option<usize>) {
    let mut chars = text.chars();
    let short = chars.by_ref().take(protocol::worker::reads::MOST_CALL_CHARS).collect();
    let cut = chars.count();
    (short, (cut > 0).then_some(cut))
}
