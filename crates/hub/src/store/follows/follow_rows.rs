use std::collections::HashSet;

use protocol::model::{
    AskKey, ChatId, Follow, FollowEnd, FollowEnded, FollowId, FollowOf, PullRequestFollow, PullRequestWatch, ToldBy,
    ToolUseId, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension, Params, Row, Transaction};

use super::super::queue::check_prompt_target;
use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, lock, required_json_at, text_at, text_from, text_of,
};
use super::kinds::{KindColumns, followed_at, kind_columns};
use super::telling::Judged;
use super::told::Told;
use crate::scheduling::Refusal;

columns! {
    /// `ask_key` is written but never read, since only finding a follow by it needs it.
    pub(super) struct FollowColumns {
        id, session_id, workspace_id, number, call, until, started_at_ms, ended_at_ms, ended, watch, told_by, told,
        kind, followed,
    }
    written as FollowValues with { ask_key }
}

impl Store {
    /// Starts `follow` in an open chat, where an agent's asking goes through `Store::follow_asked`. One that's open
    /// keeps none of what it read, which the hub keeps apart, as `Store::revise_remote_follows` says.
    #[cfg(any(test, feature = "testing"))]
    pub fn start_follow(&self, follow: &Follow) -> Result<Follow, StoreError> {
        let kept = self.transaction(|tx| insert_on(tx, follow, &Told::default(), None))?;
        self.chat_changed(&kept.chat_id, &kept.workspace_id, &[super::super::Fact::Follows]);
        Ok(kept)
    }

    /// Ends only a follow this chat still has open. Its news commits with the end.
    pub fn end_follow(&self, chat_id: &ChatId, follow: &FollowId, ended: FollowEnded) -> Result<Judged, StoreError> {
        self.transaction(|tx| {
            let open = open_follows_on(tx, "session_id = ? AND id = ?", [chat_id.as_str(), follow.as_str()])?;
            Judged::end_open_on(tx, open, ended)
        })
    }

    pub fn follow(&self, id: &FollowId) -> Result<Follow, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(&format!("SELECT {} FROM follows WHERE id = ?", FollowColumns::LIST))?;
        let follow = query.query_row([id.as_str()], follow_from_row).optional()?;
        follow.ok_or_else(|| StoreError::NotFound { kind: "wait", id: id.to_string() })
    }

    pub(crate) fn open_follows(&self, chat: &ChatId) -> Result<Vec<Follow>, StoreError> {
        open_for_chat_on(&lock(&self.reader), chat)
    }

    /// The follow the chat's ask with `key` started or last changed, whether or not it has ended.
    pub fn follow_of_key(&self, chat_id: &ChatId, key: &AskKey) -> Result<Option<Follow>, StoreError> {
        follow_by_key(&lock(&self.reader), chat_id, key)
    }

    /// Starts and pull requests need work even with no agent running. A chat follow only listens
    /// for work which already keeps the machine awake while it runs.
    pub fn follow_needs_work(&self) -> Result<bool, StoreError> {
        let conn = lock(&self.reader);
        let query =
            "SELECT EXISTS (SELECT 1 FROM follows WHERE ended_at_ms IS NULL AND told_by = ? AND kind != 'chat')";
        Ok(conn.prepare_cached(query)?.query_row([text_of(&ToldBy::Prompt)], OneValue::read)?)
    }

    /// Workspaces with an open follow of pull requests, whose pull request is read at the soonest.
    pub fn workspaces_with_follows(&self) -> Result<HashSet<WorkspaceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(
            "SELECT DISTINCT workspace_id FROM follows WHERE ended_at_ms IS NULL AND kind = 'pull_requests'",
        )?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(WorkspaceId::from)).collect::<rusqlite::Result<_>>()?)
    }
}

/// Inserts `follow`, knowing `told`, on `tx`, if its chat can follow anything, and returns it as it's kept.
pub(in crate::store) fn insert_on(
    tx: &Connection,
    follow: &Follow,
    told: &Told,
    key: Option<&AskKey>,
) -> Result<Follow, StoreError> {
    check_may_follow(tx, &follow.chat_id)?;
    let watch = kept_watch(follow);
    let KindColumns { kind, number, until, followed } = kind_columns(follow);
    let values = FollowValues {
        id: &follow.id.as_str(),
        session_id: &follow.chat_id.as_str(),
        workspace_id: &follow.workspace_id.as_str(),
        number: &number,
        call: &follow.call.as_ref().map(ToolUseId::as_str),
        until: &text_of(&until),
        started_at_ms: &follow.started_at_ms,
        ended_at_ms: &follow.ended.map(|ended| ended.at_ms),
        ended: &follow.ended.map(|ended| text_of(&ended.how)),
        watch: &watch.as_ref().map(serde_json::to_string).transpose()?,
        told_by: &text_of(&follow.told_by),
        told: &serde_json::to_string(told)?,
        kind: &text_of(&kind),
        followed: &followed,
        ask_key: &key.map(AskKey::as_str),
    };
    tx.prepare_cached(&format!("INSERT INTO follows {}", FollowValues::INSERT))?.execute(values.params())?;
    let mut kept = follow.clone();
    if let FollowOf::PullRequests(followed) = &mut kept.of {
        followed.watch = watch.map(Box::new);
    }
    Ok(kept)
}

/// An agent can still be asking while Stop ends its chat's follows, and one started after that would wake the chat.
pub(super) fn check_may_follow(tx: &Connection, chat: &ChatId) -> Result<(), StoreError> {
    check_prompt_target(tx, chat)?;
    let stopped: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM scheduled_sessions
             WHERE session_id = ? AND json_extract(control, '$.state') IN ('stopping', 'stopped'))",
        [chat.as_str()],
        OneValue::read,
    )?;
    if stopped { Err(StoreError::Refused(Refusal::Stopping)) } else { Ok(()) }
}

/// Ends every follow the chat has open, as part of stopping it. Its agent is told nothing, since that would wake it.
pub(in crate::store) fn stopped_on(tx: &Transaction<'_>, chat: &ChatId, at_ms: i64) -> Result<Judged, StoreError> {
    let open = open_follows_on(tx, "session_id = ?", [chat.as_str()])?;
    Judged::end_open_on(tx, open, FollowEnded { at_ms, how: FollowEnd::Cancelled })
}

/// Showing the follows doesn't need the history of what each has told the agent.
pub(in crate::store) fn open_for_chat_on(tx: &Connection, chat: &ChatId) -> Result<Vec<Follow>, StoreError> {
    let mut query = tx.prepare_cached(&open_query("session_id = ?"))?;
    Ok(query.query_map([chat.as_str()], follow_from_row)?.collect::<rusqlite::Result<_>>()?)
}

fn open_query(which: &str) -> String {
    format!(
        "SELECT {} FROM follows WHERE ended_at_ms IS NULL AND {which} ORDER BY started_at_ms, id",
        FollowColumns::LIST
    )
}

/// Those open `which` picks, with what each has told.
pub(in crate::store) fn open_follows_on(
    tx: &Connection,
    which: &str,
    params: impl Params,
) -> Result<Vec<(Follow, Told)>, StoreError> {
    let mut query = tx.prepare_cached(&open_query(which))?;
    Ok(query.query_map(params, told_from_row)?.collect::<rusqlite::Result<_>>()?)
}

/// None of what it read while it's open.
pub(super) fn kept_watch(follow: &Follow) -> Option<PullRequestWatch> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &follow.of else { return None };
    Some(if follow.ended.is_some() { (**watch).clone() } else { watch.recorded() })
}

pub(super) fn follow_from_row(row: &Row<'_>) -> rusqlite::Result<Follow> {
    let c = FollowColumns::at(0);
    let ended = match (row.at(c.ended_at_ms)?, row.at::<Option<String>>(c.ended)?) {
        (Some(at_ms), Some(how)) => Some(FollowEnded { at_ms, how: text_from(c.ended, how)? }),
        _ => None,
    };
    Ok(Follow {
        id: row.at::<String>(c.id)?.into(),
        chat_id: row.at::<String>(c.session_id)?.into(),
        workspace_id: row.at::<String>(c.workspace_id)?.into(),
        call: row.at::<Option<String>>(c.call)?.map(Into::into),
        started_at_ms: row.at(c.started_at_ms)?,
        ended,
        told_by: text_at(row, c.told_by)?,
        of: followed_at(row, &c)?,
    })
}

/// With what it has told, which the hub keeps apart from it.
pub(super) fn told_from_row(row: &Row<'_>) -> rusqlite::Result<(Follow, Told)> {
    Ok((follow_from_row(row)?, required_json_at(row, FollowColumns::at(0).told)?))
}

/// Whether or not it has ended. Older databases can hold duplicate call IDs, so it's the newest recorded one.
pub(super) fn follow_by_call(
    conn: &Connection,
    chat_id: &ChatId,
    call: &ToolUseId,
) -> Result<Option<Follow>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM follows WHERE session_id = ? AND call = ? ORDER BY started_at_ms DESC, id DESC LIMIT 1",
        FollowColumns::LIST
    ))?;
    Ok(query.query_row([chat_id.as_str(), call.as_str()], follow_from_row).optional()?)
}

pub(in crate::store) fn follow_by_key(
    conn: &Connection,
    chat_id: &ChatId,
    key: &AskKey,
) -> Result<Option<Follow>, StoreError> {
    let mut query = conn
        .prepare_cached(&format!("SELECT {} FROM follows WHERE session_id = ? AND ask_key = ?", FollowColumns::LIST))?;
    Ok(query.query_row([chat_id.as_str(), key.as_str()], follow_from_row).optional()?)
}
