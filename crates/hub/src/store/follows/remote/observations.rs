use super::super::super::Columns;
use super::{
    Follow, FollowColumns, FollowId, HashMap, HashSet, OneValue, OptionalExtension, Store, StoreError, WaitRead,
    WorkspaceId, follow_from_row, lock, params, text_of,
};

impl Store {
    /// Reads only due rows, rather than parsing every open observation on each timer tick.
    pub fn expire_remote_follows(&self, at_ms: i64) -> Result<Vec<Follow>, StoreError> {
        let conn = lock(&self.writer);
        let mut query = conn.prepare_cached(&format!(
            "UPDATE follows SET ended_at_ms = ?1, ended = 'timed_out' WHERE ended_at_ms IS NULL AND watch IS NOT NULL
             AND json_extract(watch, '$.deadline_at_ms') <= ?1 RETURNING {}",
            FollowColumns::LIST
        ))?;
        Ok(query.query_map([at_ms], follow_from_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The scheduler is made again after a restart, so their groups are due at once.
    pub fn remote_follows(&self) -> Result<Vec<Follow>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(&format!(
            "SELECT {} FROM follows WHERE ended_at_ms IS NULL AND watch IS NOT NULL ORDER BY started_at_ms, id",
            FollowColumns::LIST
        ))?;
        Ok(query.query_map([], follow_from_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Revises the open remote follows in `workspace`, or in every workspace for `None`, with what each last read,
    /// `reads`, which the hub keeps apart from its record. One that isn't in `reads` is judged as its record has it, so
    /// nothing it read before can end it. A follow that ends keeps what it last read in its record, in the same
    /// transaction. Under the writer lock, which cancelling takes too, so a late read never overwrites an end.
    pub fn revise_remote_follows(
        &self,
        workspace: Option<&WorkspaceId>,
        reads: &HashMap<FollowId, WaitRead>,
        mut revise: impl FnMut(&mut Follow),
    ) -> Result<Vec<Follow>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let follows = tx.prepare_cached(&format!("SELECT {} FROM follows WHERE ended_at_ms IS NULL AND watch IS NOT NULL AND (?1 IS NULL OR workspace_id = ?1) ORDER BY started_at_ms, id", FollowColumns::LIST))?
            .query_map([workspace.map(WorkspaceId::as_str)], follow_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut changed = Vec::new();
        for mut follow in follows {
            if let (Some(watch), Some(read)) = (follow.watch.as_mut(), reads.get(&follow.id)) {
                **watch = watch.recorded().with_read(read.clone());
            }
            let before = follow.clone();
            revise(&mut follow);
            if follow == before {
                continue;
            }
            changed.push(follow.clone());
            // What a judging changes of one that goes on is what it read, which its record doesn't keep.
            if follow.ended.is_none() {
                continue;
            }
            tx.execute(
                "UPDATE follows SET watch = ?, ended_at_ms = ?, ended = ? WHERE id = ? AND ended_at_ms IS NULL",
                params![
                    serde_json::to_string(&follow.watch)?,
                    follow.ended.map(|end| end.at_ms),
                    follow.ended.map(|end| text_of(&end.how)),
                    follow.id.as_str()
                ],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }
}

impl Store {
    /// Where the hub kept it apart while the follow was open. Nothing for a follow that hasn't ended, or has no watch.
    pub fn freeze_wait_read(&self, id: &FollowId, read: &WaitRead) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let ended = tx
            .prepare_cached(&format!(
                "SELECT {} FROM follows WHERE id = ? AND ended_at_ms IS NOT NULL AND watch IS NOT NULL",
                FollowColumns::LIST
            ))?
            .query_row([id.as_str()], follow_from_row)
            .optional()?;
        if let Some(watch) = ended.and_then(|follow| follow.watch) {
            let frozen = watch.with_read(read.clone());
            tx.execute(
                "UPDATE follows SET watch = ? WHERE id = ?",
                params![serde_json::to_string(&frozen)?, id.as_str()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The follows that haven't ended, so the hub forgets what it read of one that has.
    pub(crate) fn open_follow_ids(&self) -> Result<HashSet<FollowId>, StoreError> {
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached("SELECT id FROM follows WHERE ended_at_ms IS NULL")?;
        let ids = query.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(FollowId::from)).collect::<rusqlite::Result<_>>()?)
    }
}
