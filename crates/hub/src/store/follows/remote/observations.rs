use super::super::super::Columns;
use super::super::telling::{Chats, Judged, tell_end_on, tell_on};
use super::{
    Follow, FollowColumns, FollowId, FollowNews, FollowOf, HashMap, HashSet, OneValue, OptionalExtension,
    PullRequestFollow, Store, StoreError, Told, WaitRead, WorkspaceId, follow_from_row, lock, params, text_of,
    told_from_row,
};

impl Store {
    /// Reads only due rows, rather than parsing every open observation on each timer tick. One told through the queue
    /// tells its agent in the same commit.
    pub fn expire_remote_follows(&self, at_ms: i64) -> Result<Judged, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let expired = tx
            .prepare_cached(&format!(
                "UPDATE follows SET ended_at_ms = ?1, ended = 'timed_out' WHERE ended_at_ms IS NULL AND watch IS NOT NULL
                 AND json_extract(watch, '$.deadline_at_ms') <= ?1 RETURNING {}",
                FollowColumns::LIST
            ))?
            .query_map([at_ms], told_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut changed, mut chats) = (Vec::new(), Chats::default());
        for (follow, mut told) in expired {
            if tell_end_on(&tx, &follow, &mut told)? {
                chats.told(&follow);
            }
            changed.push(follow);
        }
        let chats = chats.read_on(&tx)?;
        tx.commit()?;
        Ok(Judged { changed, chats, unqueued: Vec::new() })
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
    /// nothing it read before can end it. A follow that ends keeps what it last read in its record, and one that tells
    /// news, which `revise` gives, keeps what it has told and queues the news, in the same transaction. Under the
    /// writer lock, which cancelling takes too, so a late read never overwrites an end, and an end is told only by what
    /// made it.
    pub fn revise_remote_follows(
        &self,
        workspace: Option<&WorkspaceId>,
        reads: &HashMap<FollowId, WaitRead>,
        mut revise: impl FnMut(&mut Follow, &mut Told) -> Vec<FollowNews>,
    ) -> Result<Judged, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let follows = tx.prepare_cached(&format!("SELECT {} FROM follows WHERE ended_at_ms IS NULL AND watch IS NOT NULL AND (?1 IS NULL OR workspace_id = ?1) ORDER BY started_at_ms, id", FollowColumns::LIST))?
            .query_map([workspace.map(WorkspaceId::as_str)], told_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut changed, mut chats) = (Vec::new(), Chats::default());
        for (mut follow, mut told) in follows {
            if let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of
                && let Some(read) = reads.get(&follow.id)
            {
                **watch = watch.recorded().with_read(read.clone());
            }
            let (was, had_told) = (follow.clone(), told.clone());
            let news = revise(&mut follow, &mut told);
            if (told != had_told || !news.is_empty()) && tell_on(&tx, &follow, &mut told, news)? {
                chats.told(&follow);
            }
            if follow == was {
                continue;
            }
            changed.push(follow.clone());
            // Otherwise what a judging changes of one that goes on is what it read, which its record doesn't keep.
            if follow.ended.is_none() {
                continue;
            }
            let FollowOf::PullRequests(followed) = &follow.of else { continue };
            tx.execute(
                "UPDATE follows SET watch = ?, ended_at_ms = ?, ended = ? WHERE id = ? AND ended_at_ms IS NULL",
                params![
                    serde_json::to_string(&followed.watch)?,
                    follow.ended.map(|end| end.at_ms),
                    follow.ended.map(|end| text_of(&end.how)),
                    follow.id.as_str()
                ],
            )?;
        }
        let chats = chats.read_on(&tx)?;
        tx.commit()?;
        Ok(Judged { changed, chats, unqueued: Vec::new() })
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
        if let Some(Follow { of: FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }), .. }) = ended {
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
