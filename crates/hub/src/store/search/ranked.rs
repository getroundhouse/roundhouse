use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Instant;

use protocol::client::log::{Preview, TranscriptGroup, TranscriptGroups, TranscriptPreview, TranscriptScope};
use protocol::client::transcripts::{
    Boundary, Cursor, Group, MatchRef, PreviewOutcome, Search, SearchOutcome, Spelling,
};
use protocol::find::transcript::{Rank, TranscriptMode, TranscriptQuery};
use protocol::model::{ArchiveFilter, DeviceId, WorkspaceId};
use protocol::worker::reads::{MessageKind, SearchPosition};
use ring::digest::{Context, SHA256};
use rusqlite::Connection;

use super::desktop::exchange;
use super::index::candidates;
use super::query::{dropped, messages};
use crate::store::{Store, StoreError, lock};

type Result<T> = std::result::Result<T, StoreError>;

type Hit = (Rank, Reverse<SearchPosition>);

#[derive(Clone, Copy)]
enum Read {
    // Goes at client protocol 8. Six gathers positions only when previewing.
    Counts,
    Positions,
    Verified { deadline: Instant, remaining: usize },
}

impl Read {
    fn verified(deadline: Instant) -> Self {
        Self::Verified { deadline, remaining: 64 << 20 }
    }

    fn check(self) -> Result<()> {
        if let Self::Verified { deadline, .. } = self
            && Instant::now() >= deadline
        {
            return Err(StoreError::SearchLimit);
        }
        Ok(())
    }
}

struct Ranked {
    archived: bool,
    best: Rank,
    summary: TranscriptGroup,
    hits: Vec<Hit>,
}

impl Store {
    pub(crate) fn search_page(
        &self,
        caller: &DeviceId,
        search: &Search,
        cursor: Option<Cursor>,
        deadline: Instant,
        frame_bytes: usize,
    ) -> Result<SearchOutcome> {
        let query = match TranscriptQuery::new(&search.query) {
            Ok(query) => query,
            Err(error) => return Ok(SearchOutcome::Invalid(error)),
        };
        let read = Read::verified(deadline);
        let (mode, groups) = {
            let mut conn = self.finder.try_lock_until(deadline).ok_or(StoreError::SearchLimit)?;
            let tx = conn.transaction()?;
            groups(&tx, &query, &search.scope, read)?
        };
        let base = reference_base(caller, search, mode)?;
        let ranked = groups.into_iter().map(|g| g.identify(&base, read)).collect::<Result<Vec<_>>>()?;
        page(ranked, mode, cursor, frame_bytes)
    }

    pub(crate) fn preview_match(
        &self,
        caller: &DeviceId,
        search: &Search,
        mode: Spelling,
        group: &Group,
        offset: u64,
        deadline: Instant,
    ) -> Result<PreviewOutcome> {
        let query = match TranscriptMode::from(mode).parse(&search.query) {
            Ok(query) => query,
            Err(error) => return Ok(PreviewOutcome::Invalid(error)),
        };
        let mut conn = self.finder.try_lock_until(deadline).ok_or(StoreError::SearchLimit)?;
        let tx = conn.transaction()?;
        let target = (&group.summary.workspace, group.summary.newest_ms);
        let read = Read::verified(deadline);
        let Some(current) = ranked(&tx, &query, Some(&search.scope), Some(target), read)?.pop() else {
            return Ok(PreviewOutcome::MatchesExpired);
        };
        let base = reference_base(caller, search, mode)?;
        if current.reference(&base, read)? != group.matches || current.summary != group.summary {
            return Ok(PreviewOutcome::MatchesExpired);
        }
        let Some(hit) = current.position(offset) else {
            return Ok(PreviewOutcome::OutOfRange);
        };
        Ok(PreviewOutcome::Found(exchange(&tx, &query, hit)?))
    }

    // Goes at client protocol 8. Six has no group references and carries only the newest timestamp.
    pub(crate) fn transcript_groups(
        &self,
        query: &TranscriptQuery,
        scope: &TranscriptScope,
    ) -> Result<TranscriptGroups> {
        let mut conn = lock(&self.finder);
        let tx = conn.transaction()?;
        let (mode, groups) = groups(&tx, query, scope, Read::Counts)?;
        Ok(TranscriptGroups { groups: groups.into_iter().map(|g| g.summary).collect(), mode: mode.into() })
    }

    pub(crate) fn transcript_preview(&self, ask: &TranscriptPreview, query: &TranscriptQuery) -> Result<Preview> {
        let mut conn = lock(&self.finder);
        let tx = conn.transaction()?;
        let target = (&ask.workspace, ask.newest_ms);
        let group = ranked(&tx, query, None, Some(target), Read::Positions)?.pop();
        let hit = group.as_ref().and_then(|g| g.position(ask.offset));
        Ok(Preview { exchange: hit.map(|p| exchange(&tx, query, p)).transpose()? })
    }
}

fn groups(
    conn: &Connection,
    query: &TranscriptQuery,
    scope: &TranscriptScope,
    read: Read,
) -> Result<(Spelling, Vec<Ranked>)> {
    // One or two incidental matches shouldn't hide the intended spelling.
    let typed = ranked(conn, &query.clone().without_typos(), Some(scope), None, read)?;
    if typed.len() < 3 && query.can_correct() {
        drop(typed);
        return Ok((Spelling::AllowTypos, ranked(conn, query, Some(scope), None, read)?));
    }
    Ok((Spelling::AsTyped, typed))
}

fn ranked(
    conn: &Connection,
    query: &TranscriptQuery,
    scope: Option<&TranscriptScope>,
    target: Option<(&WorkspaceId, i64)>,
    mut read: Read,
) -> Result<Vec<Ranked>> {
    // Read one workspace directly on each arrow press, without walking the hub’s posting list.
    let indexed = if target.is_none() { candidates(query) } else { None };
    let mut groups = BTreeMap::new();
    let limits = read;
    messages(
        conn,
        scope.and_then(|s| s.project_id.as_ref()),
        target.map(|(id, _)| id),
        None,
        indexed.as_deref(),
        |status| {
            limits.check()?;
            Ok(scope.is_none_or(|s| s.archive.lists(status)))
        },
        |id, status, chat, message| {
            // Later arrivals leave the search intact. An equal-time insertion can shift an offset.
            if target.is_some_and(|(_, newest)| message.at_ms > newest) {
                return Ok(());
            }
            let Some(found) = query.in_message(&message.text) else { return Ok(()) };
            let hit = SearchPosition { chat, at_ms: message.at_ms, seq: message.seq };
            if message.kind != MessageKind::Reply && dropped(conn, &hit, &message)? {
                return Ok(());
            }
            let rank = found.rank;
            let group = groups.entry(id.clone()).or_insert_with(|| Ranked {
                archived: ArchiveFilter::Only.lists(status),
                best: rank,
                summary: TranscriptGroup { workspace: id, count: 0, newest_ms: hit.at_ms },
                hits: Vec::new(),
            });
            group.best = group.best.min(rank);
            group.summary.count += 1;
            group.summary.newest_ms = group.summary.newest_ms.max(hit.at_ms);
            if let Read::Verified { remaining, .. } = &mut read {
                // Include spare vector capacity and the map entry for each new workspace.
                let mut bytes = 2 * size_of::<Hit>() + hit.chat.as_str().len();
                if group.summary.count == 1 {
                    bytes += 2 * group.summary.workspace.as_str().len() + size_of::<Ranked>() + 256;
                }
                *remaining = remaining.checked_sub(bytes).ok_or(StoreError::SearchLimit)?;
            }
            if !matches!(read, Read::Counts) {
                group.hits.push((rank, Reverse(hit)));
            }
            Ok::<_, StoreError>(())
        },
    )?;
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_key(|g| (g.archived, g.best, Reverse(g.summary.newest_ms)));
    for group in &mut groups {
        read.check()?;
        group.hits.sort_unstable();
    }
    Ok(groups)
}

fn reference_base(caller: &DeviceId, search: &Search, mode: Spelling) -> Result<Context> {
    let mut hash = Context::new(&SHA256);
    hash.update(&serde_json::to_vec(&(caller, &search.query, &search.scope, TranscriptMode::from(mode)))?);
    Ok(hash)
}

impl Ranked {
    fn position(&self, offset: u64) -> Option<&SearchPosition> {
        let (_, Reverse(hit)) = self.hits.get(usize::try_from(offset).ok()?)?;
        Some(hit)
    }

    fn identify(self, base: &Context, read: Read) -> Result<Group> {
        let matches = self.reference(base, read)?;
        Ok(Group { summary: self.summary, matches })
    }

    fn reference(&self, base: &Context, read: Read) -> Result<MatchRef> {
        let mut hash = base.clone();
        hash.update(&serde_json::to_vec(&self.summary)?);
        // Events are immutable. Hash their positions in preview order, independent of SQLite's scan order.
        for (_, Reverse(hit)) in &self.hits {
            read.check()?;
            hash.update(&serde_json::to_vec(hit)?);
        }
        Ok(MatchRef(finish(hash)))
    }
}

fn finish(hash: Context) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes.copy_from_slice(hash.finish().as_ref());
    bytes
}

fn page(groups: Vec<Group>, mode: Spelling, cursor: Option<Cursor>, frame_bytes: usize) -> Result<SearchOutcome> {
    let start = usize::try_from(cursor.map_or(0, |c| c.start)).map_err(|_| StoreError::SearchLimit)?;
    if cursor.is_some() && (start == 0 || start >= groups.len()) {
        return Ok(SearchOutcome::CursorExpired);
    }
    // The envelope and cursor fit in 256 bytes. A numbered group needs at most 128 plus its workspace ID.
    let mut left = frame_bytes.saturating_sub(256);
    let mut end = start;
    for group in &groups[start..] {
        let Some(rest) = left.checked_sub(128 + group.summary.workspace.as_str().len()) else { break };
        left = rest;
        end += 1;
    }
    if end == start && start < groups.len() {
        return Err(StoreError::SearchLimit);
    }
    let mut hash = Context::new(&SHA256);
    for group in &groups {
        hash.update(&group.matches.0);
    }
    let boundary = Boundary(finish(hash));
    if cursor.is_some_and(|c| c.boundary != boundary) {
        return Ok(SearchOutcome::CursorExpired);
    }
    let next = (end < groups.len())
        .then_some(Cursor { start: u32::try_from(end).map_err(|_| StoreError::SearchLimit)?, boundary });
    Ok(SearchOutcome::Found { mode, groups: groups.into_iter().skip(start).take(end - start).collect(), next })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::fixtures::events::user_prompt;

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn a_busy_reader_or_an_exhausted_scan_cannot_answer_with_partial_results() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        store.seed_events(&"s".into(), &[(1, user_prompt("plan"))]).unwrap();
        let scope = TranscriptScope::default();
        let search = Search { query: "plan".into(), scope: scope.clone() };
        let caller = "phone".into();
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::scope(|threads| {
            let held = lock(&store.finder);
            threads.spawn(|| {
                let deadline = Instant::now() + Duration::from_millis(50);
                let result = store.search_page(&caller, &search, None, deadline, 4096);
                send.send(result).unwrap();
            });
            let result = recv.recv_timeout(Duration::from_secs(5));
            drop(held);
            assert!(matches!(result, Ok(Err(StoreError::SearchLimit))));
        });

        let query = TranscriptQuery::new("plan").unwrap();
        let conn = lock(&store.finder);
        let exhausted = Read::Verified { deadline: Instant::now() + Duration::from_secs(5), remaining: 1 };
        for read in [Read::verified(Instant::now()), exhausted] {
            assert!(matches!(groups(&conn, &query, &scope, read), Err(StoreError::SearchLimit)));
        }
    }
}
