use std::collections::HashSet;

use protocol::model::{
    AskKey, Follow, FollowEnd, FollowEnded, FollowId, FollowOf, PullRequestFollow, PullRequestWatch, SessionId, ToldBy,
    ToolUseId, WorkspaceId, WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Params, Row, params};

use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, lock, required_json_at, text_at, text_from, text_of,
};
use super::kinds::{KindColumns, followed_at, kind_columns};
use super::telling::tell_end_on;
use super::told::Told;

columns! {
    /// `ask_key` is written but never read, since only finding a follow by it needs it.
    pub(super) struct FollowColumns {
        id, session_id, workspace_id, number, call, until, started_at_ms, ended_at_ms, ended, watch, told_by, told,
        kind, followed,
    }
    written as FollowValues with { ask_key }
}

impl Store {
    /// Starts `follow` in an open chat. Retrying a tool call returns its original follow, even after it ends. One
    /// that's open keeps none of what it read, which the hub keeps apart, as `Store::revise_remote_follows` says.
    pub fn start_follow(&self, follow: &Follow) -> Result<Follow, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(call) = &follow.call
            && let Some(earlier) = follow_by_call(&tx, &follow.session_id, call)?
        {
            return Ok(earlier);
        }
        let kept = insert_on(&tx, follow, &Told::default(), None)?;
        tx.commit()?;
        Ok(kept)
    }

    /// Calls off the workspace's open follows, as it starts being archived, and returns them. The agent hears of each
    /// told through the queue if it goes on, as after an archive that fails.
    pub fn call_off_workspace_follows(
        &self,
        workspace_id: &WorkspaceId,
        at_ms: i64,
    ) -> Result<Vec<Follow>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let open = open_follows_on(&tx, "workspace_id = ?", [workspace_id.as_str()])?;
        let called_off = call_off_on(&tx, open, FollowEnd::Cancelled, at_ms)?;
        tx.commit()?;
        Ok(called_off)
    }

    /// If it's one the session has open, as the person's Stop calls it off. One told through the queue tells its agent
    /// so in the same commit. Returns it, if it was open.
    pub fn call_off_session_follow(
        &self,
        session_id: &SessionId,
        follow: &FollowId,
        at_ms: i64,
    ) -> Result<Option<Follow>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let open = open_follows_on(&tx, "session_id = ? AND id = ?", [session_id.as_str(), follow.as_str()])?;
        let called_off = call_off_on(&tx, open, FollowEnd::CalledOffByPerson, at_ms)?;
        tx.commit()?;
        Ok(called_off.into_iter().next())
    }

    pub fn follow(&self, id: &FollowId) -> Result<Follow, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(&format!("SELECT {} FROM follows WHERE id = ?", FollowColumns::LIST))?;
        let follow = query.query_row([id.as_str()], follow_from_row).optional()?;
        follow.ok_or_else(|| StoreError::NotFound { kind: "wait", id: id.to_string() })
    }

    /// The follow the chat's ask with `key` started or last changed, whether or not it has ended.
    pub fn follow_of_key(&self, session_id: &SessionId, key: &AskKey) -> Result<Option<Follow>, StoreError> {
        follow_by_key(&lock(&self.reader), session_id, key)
    }

    /// Whether or not it has ended.
    pub fn follow_of_call(&self, session_id: &SessionId, call: &ToolUseId) -> Result<Option<Follow>, StoreError> {
        follow_by_call(&lock(&self.reader), session_id, call)
    }

    /// Returns it if this ended it.
    pub fn end_follow(&self, id: &FollowId, ended: FollowEnded) -> Result<Option<Follow>, StoreError> {
        let conn = lock(&self.writer);
        let mut update = conn.prepare_cached(&format!(
            "UPDATE follows SET ended_at_ms = ?, ended = ? WHERE id = ? AND ended_at_ms IS NULL RETURNING {}",
            FollowColumns::LIST
        ))?;
        Ok(update.query_row(params![ended.at_ms, text_of(&ended.how), id.as_str()], follow_from_row).optional()?)
    }

    /// Those with an open follow told by its task, which their agent's CLI lists among the agent's tasks.
    pub fn sessions_following_by_task(&self) -> Result<HashSet<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query =
            conn.prepare_cached("SELECT DISTINCT session_id FROM follows WHERE ended_at_ms IS NULL AND told_by = ?")?;
        let ids = query.query_map([text_of(&ToldBy::Task)], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(SessionId::from)).collect::<rusqlite::Result<_>>()?)
    }

    /// Starts and pull requests need work even with no agent running. A chat follow only listens
    /// for work which already keeps the machine awake while it runs.
    pub fn follow_needs_work(&self) -> Result<bool, StoreError> {
        let conn = lock(&self.reader);
        let query =
            "SELECT EXISTS (SELECT 1 FROM follows WHERE ended_at_ms IS NULL AND told_by = ? AND kind != 'chat')";
        Ok(conn.prepare_cached(query)?.query_row([text_of(&ToldBy::Queue)], OneValue::read)?)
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

/// Inserts `follow`, knowing `told`, on `tx`, if its chat is open in a ready workspace, and returns it as it's kept.
pub(in crate::store) fn insert_on(
    tx: &Connection,
    follow: &Follow,
    told: &Told,
    key: Option<&AskKey>,
) -> Result<Follow, StoreError> {
    let open: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions JOIN workspaces ON workspaces.id = sessions.workspace_id
             WHERE sessions.id = ? AND workspaces.id = ? AND sessions.closed_at_ms IS NULL AND workspaces.status = ?)",
        params![follow.session_id.as_str(), follow.workspace_id.as_str(), text_of(&WorkspaceStatus::Ready)],
        OneValue::read,
    )?;
    if !open {
        return Err(StoreError::NotFound { kind: "open chat in a ready workspace", id: follow.session_id.to_string() });
    }
    let watch = kept_watch(follow);
    let KindColumns { kind, number, until, followed } = kind_columns(follow);
    let values = FollowValues {
        id: &follow.id.as_str(),
        session_id: &follow.session_id.as_str(),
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

/// Calls off the chat's open follows, on `tx`, as it's closed.
pub(in crate::store) fn call_off_chat_follows_on(
    tx: &Connection,
    id: &SessionId,
    at_ms: i64,
) -> Result<(), StoreError> {
    let open = open_follows_on(tx, "session_id = ?", [id.as_str()])?;
    call_off_on(tx, open, FollowEnd::Cancelled, at_ms)?;
    Ok(())
}

/// Ends each of `open` as the person does, on `tx`. One told through the queue is called off by the person, which its
/// agent is told of at its next chance. One told by its task ends `by_task`, which its task tells. Returns each as it
/// ended.
fn call_off_on(
    tx: &Connection,
    open: Vec<(Follow, Told)>,
    by_task: FollowEnd,
    at_ms: i64,
) -> Result<Vec<Follow>, StoreError> {
    let mut called_off = Vec::new();
    for (mut follow, mut told) in open {
        let how = if follow.told_by == ToldBy::Queue { FollowEnd::CalledOffByPerson } else { by_task };
        end_on(tx, &mut follow, &mut told, FollowEnded { at_ms, how })?;
        called_off.push(follow);
    }
    Ok(called_off)
}

pub(super) fn end_on(
    tx: &Connection,
    follow: &mut Follow,
    told: &mut Told,
    ended: FollowEnded,
) -> Result<bool, StoreError> {
    follow.ended = Some(ended);
    let end = "UPDATE follows SET ended_at_ms = ?, ended = ? WHERE id = ?";
    tx.prepare_cached(end)?.execute(params![ended.at_ms, text_of(&ended.how), follow.id.as_str()])?;
    tell_end_on(tx, follow, told)
}

/// Those open `which` picks, with what each has told.
pub(in crate::store) fn open_follows_on(
    tx: &Connection,
    which: &str,
    params: impl Params,
) -> Result<Vec<(Follow, Told)>, StoreError> {
    let mut query = tx.prepare_cached(&format!(
        "SELECT {} FROM follows WHERE ended_at_ms IS NULL AND {which} ORDER BY started_at_ms, id",
        FollowColumns::LIST
    ))?;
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
        session_id: row.at::<String>(c.session_id)?.into(),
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

/// Older databases can hold duplicate call IDs, so both retry paths choose the newest recorded one.
fn follow_by_call(conn: &Connection, session_id: &SessionId, call: &ToolUseId) -> Result<Option<Follow>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM follows WHERE session_id = ? AND call = ? ORDER BY started_at_ms DESC, id DESC LIMIT 1",
        FollowColumns::LIST
    ))?;
    Ok(query.query_row([session_id.as_str(), call.as_str()], follow_from_row).optional()?)
}

pub(in crate::store) fn follow_by_key(
    conn: &Connection,
    session_id: &SessionId,
    key: &AskKey,
) -> Result<Option<Follow>, StoreError> {
    let mut query = conn
        .prepare_cached(&format!("SELECT {} FROM follows WHERE session_id = ? AND ask_key = ?", FollowColumns::LIST))?;
    Ok(query.query_row([session_id.as_str(), key.as_str()], follow_from_row).optional()?)
}
