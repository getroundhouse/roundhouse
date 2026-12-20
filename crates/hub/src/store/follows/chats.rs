//! Registration and delivery share the store writer. A prompt can only become visible after
//! the follow that should hear the agent's response.
use protocol::model::{
    ChatNews, Follow, FollowEnd, FollowEnded, FollowId, FollowNews, FollowOf, SessionId, ToldBy, WorkspaceId,
};
use rusqlite::{Connection, params};

use super::super::queue::check_prompt_target;
use super::super::{Saved, Store, StoreError, lock};
use super::telling::{Chats, Judged, tell_on};
use super::{Told, insert_on, open_follows_on};

impl Store {
    pub(crate) fn follow_chat(&self, caller: &SessionId, target: &SessionId) -> Result<Saved, StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        check_prompt_target(&tx, target)?;
        let saved = Saved::Follow(ensure_on(&tx, caller, target, self.clock.now_ms())?);
        self.commit_rpc(tx, || saved.clone())?;
        Ok(saved)
    }
}

pub(in crate::store) fn ensure_on(
    tx: &Connection,
    caller: &SessionId,
    target: &SessionId,
    at_ms: i64,
) -> Result<FollowId, StoreError> {
    let same = "kind = 'chat' AND followed = ? AND session_id = ?";
    if let Some((open, _)) = open_follows_on(tx, same, params![target.as_str(), caller.as_str()])?.pop() {
        return Ok(open.id);
    }
    let source = super::super::reading::session_on(tx, caller)?.session;
    let follow = Follow {
        id: uuid::Uuid::new_v4().to_string().into(),
        session_id: caller.clone(),
        workspace_id: source.workspace_id,
        call: None,
        started_at_ms: at_ms,
        ended: None,
        told_by: ToldBy::Queue,
        of: FollowOf::Chat { session: target.clone() },
    };
    insert_on(tx, &follow, &Told::default(), None)?;
    Ok(follow.id)
}

/// Only events with a recipient pay for reading the target's tasks or preparing a preview.
pub(in crate::store) fn inform_on(
    tx: &Connection,
    session: &SessionId,
    event: impl FnOnce() -> Result<ChatNews, StoreError>,
) -> Result<Judged, StoreError> {
    let open = open_follows_on(tx, "kind='chat' AND followed=?", [session.as_str()])?;
    if open.is_empty() {
        return Ok(Judged::default());
    }
    let news = FollowNews::Chat { session: session.clone(), event: Box::new(event()?) };
    let mut chats = Chats::default();
    for (follow, mut told) in open {
        if tell_on(tx, &follow, &mut told, vec![news.clone()])? {
            chats.told(&follow);
        }
    }
    Ok(Judged { chats: chats.read_on(tx)?, ..Judged::default() })
}

pub(in crate::store) fn closed_on(tx: &Connection, id: &SessionId, at_ms: i64) -> Result<Judged, StoreError> {
    let open = open_follows_on(tx, "kind='chat' AND followed=?", [id.as_str()])?;
    end_on(tx, open, at_ms, FollowEnd::ChatClosed)
}

pub(in crate::store) fn archived_on(tx: &Connection, id: &WorkspaceId, at_ms: i64) -> Result<Judged, StoreError> {
    let open = open_follows_on(
        tx,
        "kind='chat' AND followed IN (SELECT id FROM sessions WHERE workspace_id=?)",
        [id.as_str()],
    )?;
    end_on(tx, open, at_ms, FollowEnd::WorkspaceArchived)
}

fn end_on(tx: &Connection, open: Vec<(Follow, Told)>, at_ms: i64, how: FollowEnd) -> Result<Judged, StoreError> {
    let mut chats = Chats::default();
    let mut changed = Vec::new();
    for (mut follow, mut told) in open {
        if super::follow_rows::end_on(tx, &mut follow, &mut told, FollowEnded { at_ms, how })? {
            chats.told(&follow);
        }
        changed.push(follow);
    }
    Ok(Judged { changed, chats: chats.read_on(tx)?, ..Judged::default() })
}

pub(in crate::store) fn preview(text: &str) -> (String, Option<usize>) {
    let mut chars = text.chars();
    let short = chars.by_ref().take(protocol::worker::reads::MOST_CALL_CHARS).collect();
    let cut = chars.count();
    (short, (cut > 0).then_some(cut))
}
