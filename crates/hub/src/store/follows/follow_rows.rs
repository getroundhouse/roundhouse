use std::collections::HashSet;

use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowId, PullRequestWatch, SessionId, ToolUseId, WorkspaceId, WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, json_from, lock, text_at, text_from, text_of,
};

columns! {
    pub(super) struct FollowColumns {
        id, session_id, workspace_id, number, call, until, started_at_ms, ended_at_ms, ended, watch,
    }
    written as FollowValues
}

impl Store {
    /// Starts `follow` in an open chat. Retrying a tool call returns its original follow, even after it ends. One
    /// that's open keeps none of what it read, which the hub keeps apart, as `Store::revise_remote_follows` says.
    pub fn start_follow(&self, follow: &Follow) -> Result<Follow, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(call) = &follow.call {
            let earlier = follow_by_call(&tx, &follow.session_id, call)?;
            if let Some(earlier) = earlier {
                return Ok(earlier);
            }
        }
        let open: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM sessions JOIN workspaces ON workspaces.id = sessions.workspace_id
                 WHERE sessions.id = ? AND workspaces.id = ? AND sessions.closed_at_ms IS NULL AND workspaces.status = ?)",
            params![follow.session_id.as_str(), follow.workspace_id.as_str(), text_of(&WorkspaceStatus::Ready)],
            OneValue::read,
        )?;
        if !open {
            return Err(StoreError::NotFound {
                kind: "open chat in a ready workspace",
                id: follow.session_id.to_string(),
            });
        }
        let kept = Follow { watch: kept_watch(follow).map(Box::new), ..follow.clone() };
        let values = FollowValues {
            id: &follow.id.as_str(),
            session_id: &follow.session_id.as_str(),
            workspace_id: &follow.workspace_id.as_str(),
            number: &follow.number,
            call: &follow.call.as_ref().map(ToolUseId::as_str),
            until: &text_of(&follow.until),
            started_at_ms: &follow.started_at_ms,
            ended_at_ms: &follow.ended.map(|ended| ended.at_ms),
            ended: &follow.ended.map(|ended| text_of(&ended.how)),
            watch: &kept.watch.as_ref().map(serde_json::to_string).transpose()?,
        };
        tx.prepare_cached(&format!("INSERT INTO follows {}", FollowValues::INSERT))?.execute(values.params())?;
        tx.commit()?;
        Ok(kept)
    }

    /// Ends the workspace's open follows as cancelled, as it starts being archived, and returns them.
    pub fn call_off_workspace_follows(
        &self,
        workspace_id: &WorkspaceId,
        at_ms: i64,
    ) -> Result<Vec<Follow>, StoreError> {
        let conn = lock(&self.writer);
        let mut query = conn.prepare_cached(&format!(
            "UPDATE follows SET ended_at_ms = ?, ended = ? WHERE workspace_id = ? AND ended_at_ms IS NULL RETURNING {}",
            FollowColumns::LIST
        ))?;
        let follows =
            query.query_map(params![at_ms, text_of(&FollowEnd::Cancelled), workspace_id.as_str()], follow_from_row)?;
        Ok(follows.collect::<rusqlite::Result<_>>()?)
    }

    /// If it's the one the session has open. Returns it, if it was.
    pub fn call_off_session_follow(
        &self,
        session_id: &SessionId,
        follow: &FollowId,
        at_ms: i64,
    ) -> Result<Option<FollowId>, StoreError> {
        Ok(call_off(&lock(&self.writer), session_id, Some(follow), at_ms, FollowEnd::CalledOffByPerson)?)
    }

    pub fn follow(&self, id: &FollowId) -> Result<Follow, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(&format!("SELECT {} FROM follows WHERE id = ?", FollowColumns::LIST))?;
        let follow = query.query_row([id.as_str()], follow_from_row).optional()?;
        follow.ok_or_else(|| StoreError::NotFound { kind: "wait", id: id.to_string() })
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

    pub fn sessions_following(&self) -> Result<HashSet<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached("SELECT DISTINCT session_id FROM follows WHERE ended_at_ms IS NULL")?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(SessionId::from)).collect::<rusqlite::Result<_>>()?)
    }

    /// Workspaces with an open follow, whose pull request is read at the soonest.
    pub fn workspaces_with_follows(&self) -> Result<HashSet<WorkspaceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached("SELECT DISTINCT workspace_id FROM follows WHERE ended_at_ms IS NULL")?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(WorkspaceId::from)).collect::<rusqlite::Result<_>>()?)
    }
}

/// If it has one, and it's `follow` when that's given.
fn call_off(
    conn: &Connection,
    session_id: &SessionId,
    follow: Option<&FollowId>,
    at_ms: i64,
    how: FollowEnd,
) -> rusqlite::Result<Option<FollowId>> {
    conn.prepare_cached(
        "UPDATE follows SET ended_at_ms = ?1, ended = ?2
             WHERE session_id = ?3 AND (?4 IS NULL OR id = ?4) AND ended_at_ms IS NULL RETURNING id",
    )?
    .query_row(
        params![at_ms, text_of(&how), session_id.as_str(), follow.map(FollowId::as_str)],
        OneValue::read::<String>,
    )
    .optional()
    .map(|id| id.map(FollowId::from))
}

/// None of what it read while it's open.
fn kept_watch(follow: &Follow) -> Option<PullRequestWatch> {
    let watch = follow.watch.as_deref()?;
    Some(if follow.ended.is_some() { watch.clone() } else { watch.recorded() })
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
        number: row.at(c.number)?,
        call: row.at::<Option<String>>(c.call)?.map(Into::into),
        until: text_at(row, c.until)?,
        started_at_ms: row.at(c.started_at_ms)?,
        ended,
        watch: row.at::<Option<String>>(c.watch)?.map(|json| json_from(c.watch, &json)).transpose()?,
    })
}

/// Older databases can hold duplicate call IDs, so both retry paths choose the newest recorded one.
fn follow_by_call(conn: &Connection, session_id: &SessionId, call: &ToolUseId) -> Result<Option<Follow>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM follows WHERE session_id = ? AND call = ? ORDER BY started_at_ms DESC, id DESC LIMIT 1",
        FollowColumns::LIST
    ))?;
    Ok(query.query_row([session_id.as_str(), call.as_str()], follow_from_row).optional()?)
}
