use std::time::Instant;

use protocol::client::log::{Preview, TranscriptGroup, TranscriptGroups, TranscriptPreview, TranscriptScope};
use protocol::client::transcripts::{PreviewOutcome, Search, SearchOutcome, Spelling};
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};
use protocol::model::WorkspaceId;
use rusqlite::Connection;

use super::corpus::{Corpus, Kept};
use super::desktop::exchange;
use super::index::candidates;
use super::loading::{BATCH, Finder};
use super::tally::{Ranked, Read, Tally, Target};
use crate::store::{OneValue, Store, StoreError, lock};

type Result<T> = std::result::Result<T, StoreError>;

impl Store {
    /// Every matching workspace in one reply of at most `frame_bytes`, or none.
    pub(crate) fn search_groups(
        &self,
        search: &Search,
        deadline: Instant,
        frame_bytes: usize,
    ) -> Result<SearchOutcome> {
        let query = match TranscriptQuery::new(&search.query) {
            Ok(query) => query,
            Err(error) => return Ok(SearchOutcome::Invalid(error)),
        };
        let mut finder = self.finder.try_lock_until(deadline).ok_or(StoreError::SearchLimit)?;
        let Finder { conn, corpus, .. } = &mut *finder;
        let tx = conn.transaction()?;
        let (mode, groups) = groups(&tx, corpus, &query, &search.scope, Read::until(deadline))?;
        let groups: Vec<_> = groups.into_iter().map(|g| g.summary).collect();
        if most_encoded(&groups) > frame_bytes {
            return Err(StoreError::SearchLimit);
        }
        Ok(SearchOutcome::Found { mode, groups })
    }

    pub(crate) fn preview_match(
        &self,
        search: &Search,
        mode: Spelling,
        target: (&WorkspaceId, i64),
        offset: u64,
        deadline: Instant,
    ) -> Result<PreviewOutcome> {
        let query = match TranscriptMode::from(mode).parse(&search.query) {
            Ok(query) => query,
            Err(error) => return Ok(PreviewOutcome::Invalid(error)),
        };
        let mut finder = self.finder.try_lock_until(deadline).ok_or(StoreError::SearchLimit)?;
        let Finder { conn, corpus, .. } = &mut *finder;
        let tx = conn.transaction()?;
        let target = Target { workspace: target.0, newest_ms: target.1 };
        let group = ranked(&tx, corpus, &query, Some(&search.scope), Some(target), Read::until(deadline))?.pop();
        let count = group.as_ref().map_or(0, |g| g.summary.count);
        let Some(hit) = group.as_ref().and_then(|g| g.position(offset)) else {
            return Ok(PreviewOutcome::OutOfRange { count });
        };
        Ok(PreviewOutcome::Found { exchange: exchange(&tx, &query, hit)?, count })
    }

    // Goes at client protocol 8. Six carries the spelling mode as text and has no deadline.
    pub(crate) fn transcript_groups(
        &self,
        query: &TranscriptQuery,
        scope: &TranscriptScope,
    ) -> Result<TranscriptGroups> {
        let mut finder = lock(&self.finder);
        let Finder { conn, corpus, .. } = &mut *finder;
        let tx = conn.transaction()?;
        let (mode, groups) = groups(&tx, corpus, query, scope, Read::Unbounded)?;
        Ok(TranscriptGroups { groups: groups.into_iter().map(|g| g.summary).collect(), mode: mode.into() })
    }

    // Goes at client protocol 8. Six previews without the search's filters or the current count.
    pub(crate) fn transcript_preview(&self, ask: &TranscriptPreview, query: &TranscriptQuery) -> Result<Preview> {
        let mut finder = lock(&self.finder);
        let Finder { conn, corpus, .. } = &mut *finder;
        let tx = conn.transaction()?;
        let target = Target { workspace: &ask.workspace, newest_ms: ask.newest_ms };
        let group = ranked(&tx, corpus, query, None, Some(target), Read::Unbounded)?.pop();
        let hit = group.as_ref().and_then(|g| g.position(ask.offset));
        Ok(Preview { exchange: hit.map(|p| exchange(&tx, query, p)).transpose()? })
    }
}

/// No less than the reply takes encoded: its envelope fits in 64 bytes, and a group in 32 and its workspace ID.
fn most_encoded(groups: &[TranscriptGroup]) -> usize {
    64 + groups.iter().map(|group| 32 + group.workspace.as_str().len()).sum::<usize>()
}

pub(super) fn groups(
    conn: &Connection,
    corpus: &mut Corpus,
    query: &TranscriptQuery,
    scope: &TranscriptScope,
    read: Read,
) -> Result<(Spelling, Vec<Ranked>)> {
    // One or two incidental matches shouldn't hide the intended spelling.
    let typed = ranked(conn, corpus, &query.clone().without_typos(), Some(scope), None, read)?;
    if typed.len() < 3 && query.can_correct() {
        drop(typed);
        return Ok((Spelling::AllowTypos, ranked(conn, corpus, query, Some(scope), None, read)?));
    }
    Ok((Spelling::AsTyped, typed))
}

/// Read one workspace directly on each arrow press, without walking the hub’s posting list.
const IN_WORKSPACE: &str =
    "SELECT m.id FROM sessions s JOIN transcript_messages m ON m.chat=s.id WHERE s.workspace_id=?1";
const WITH_TRIGRAMS: &str = "SELECT rowid FROM transcript_grams WHERE transcript_grams MATCH ?1";
/// A query shorter than a trigram reads every message.
const EVERY_MESSAGE: &str = "SELECT id FROM transcript_messages WHERE ?1 IS NULL";

/// The transaction says which messages exist and which the search may show. Their text comes from the corpus, which
/// reads what it lacks through the same transaction.
fn ranked(
    conn: &Connection,
    corpus: &mut Corpus,
    query: &TranscriptQuery,
    scope: Option<&TranscriptScope>,
    target: Option<Target<'_>>,
    read: Read,
) -> Result<Vec<Ranked>> {
    let trigrams = if target.is_none() { candidates(query) } else { None };
    let (sql, param) = match (target, &trigrams) {
        (Some(target), _) => (IN_WORKSPACE, Some(target.workspace.as_str())),
        (None, Some(terms)) => (WITH_TRIGRAMS, Some(terms.as_str())),
        (None, None) => (EVERY_MESSAGE, None),
    };
    let mut tally = Tally::new(conn, query, scope, target, read);
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query([param])?;
    let mut missing = Vec::with_capacity(BATCH);
    while let Some(row) = rows.next()? {
        let id = OneValue::read(row)?;
        match corpus.get(id) {
            Kept::Message(entry) => tally.consider(entry)?,
            Kept::NotAMessage => {}
            Kept::Unread => missing.push(id),
        }
        if missing.len() == BATCH {
            tally.read(corpus, &mut missing)?;
        }
    }
    tally.read(corpus, &mut missing)?;
    tally.finish()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::fixtures::events::user_prompt;

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn a_reply_is_never_larger_encoded_than_the_search_takes_it_to_be() {
        let group = |id: String| TranscriptGroup { workspace: id.into(), count: u64::MAX, newest_ms: i64::MIN };
        let lists =
            [Vec::new(), vec![String::new()], vec!["w".repeat(70_000), "x".into()], vec!["y".repeat(30); 70_000]];
        for ids in lists {
            let groups: Vec<_> = ids.into_iter().map(group).collect();
            let most = most_encoded(&groups);
            let reply = SearchOutcome::Found { mode: Spelling::AllowTypos, groups };
            assert!(rrpc::encode(&reply).unwrap().len() <= most);
        }
    }

    #[test]
    fn a_busy_reader_or_an_exhausted_scan_cannot_answer_with_partial_results() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        store.seed_events(&"s".into(), &[(1, user_prompt("plan"))]).unwrap();
        let scope = TranscriptScope::default();
        let search = Search { query: "plan".into(), scope: scope.clone() };
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::scope(|threads| {
            let held = lock(&store.finder);
            threads.spawn(|| {
                let deadline = Instant::now() + Duration::from_millis(50);
                let listed = store.search_groups(&search, deadline, 4096).map(|_| ());
                let target = (&"w".into(), 1);
                let shown = store.preview_match(&search, Spelling::AsTyped, target, 0, deadline).map(|_| ());
                send.send([listed, shown]).unwrap();
            });
            let results = recv.recv_timeout(Duration::from_secs(5));
            drop(held);
            assert!(matches!(results, Ok([Err(StoreError::SearchLimit), Err(StoreError::SearchLimit)])));
        });

        let query = TranscriptQuery::new("plan").unwrap();
        let mut finder = lock(&store.finder);
        let Finder { conn, corpus, .. } = &mut *finder;
        let later = Instant::now() + Duration::from_secs(5);
        let exhausted = Read::Bounded { deadline: later, remaining: 1 };
        for read in [Read::until(Instant::now()), exhausted] {
            assert!(matches!(groups(conn, corpus, &query, &scope, read), Err(StoreError::SearchLimit)));
        }
        // A preview keeps positions, which a list of counts doesn't pay for.
        let one_workspace = Read::Bounded { deadline: later, remaining: 2 + size_of::<Ranked>() + 256 };
        assert_eq!(groups(conn, corpus, &query, &scope, one_workspace).unwrap().1.len(), 1);
        let target = Some(Target { workspace: &"w".into(), newest_ms: 1 });
        let kept = ranked(conn, corpus, &query, Some(&scope), target, one_workspace);
        assert!(matches!(kept, Err(StoreError::SearchLimit)));
    }
}
