//! Counts a search's matches by workspace as it reads them, asking SQLite what each chat's workspace is and whether a
//! prompt still stands.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Instant;

use protocol::client::log::{TranscriptGroup, TranscriptScope};
use protocol::find::transcript::{Rank, TranscriptQuery};
use protocol::model::{ArchiveFilter, ProjectId, SessionId, WorkspaceId, WorkspaceStatus};
use protocol::worker::reads::SearchPosition;
use rusqlite::{Connection, OptionalExtension};

use super::corpus::{Corpus, Entry};
use super::loading::messages;
use super::query::dropped;
use crate::store::{ByColumn, Columns, StoreError, columns, text_at};

type Result<T> = std::result::Result<T, StoreError>;

type Hit = (Rank, Reverse<SearchPosition>);

#[derive(Clone, Copy)]
pub(super) enum Read {
    // Goes at client protocol 8. Six reads without a deadline or a memory bound.
    Unbounded,
    Bounded { deadline: Instant, remaining: usize },
}

impl Read {
    pub(super) fn until(deadline: Instant) -> Self {
        Self::Bounded { deadline, remaining: 64 << 20 }
    }

    fn check(self) -> Result<()> {
        if let Self::Bounded { deadline, .. } = self
            && Instant::now() >= deadline
        {
            return Err(StoreError::SearchLimit);
        }
        Ok(())
    }

    fn spend(&mut self, bytes: usize) -> Result<()> {
        if let Self::Bounded { remaining, .. } = self {
            *remaining = remaining.checked_sub(bytes).ok_or(StoreError::SearchLimit)?;
        }
        Ok(())
    }
}

pub(super) struct Ranked {
    archived: bool,
    best: Rank,
    pub(super) summary: TranscriptGroup,
    /// Only a preview's one workspace keeps them.
    hits: Vec<Hit>,
}

/// One workspace's matches up to the newest its search reported, so later arrivals leave the offsets alone.
#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pub(super) workspace: &'a WorkspaceId,
    pub(super) newest_ms: i64,
}

#[derive(Clone, Copy)]
enum Place {
    Unknown,
    /// Outside the search's filters, or in no workspace.
    Outside,
    In {
        group: usize,
        /// Whether the chat has dropped any prompt, so most chats skip the question for each match.
        drops: bool,
    },
}

pub(super) struct Tally<'a> {
    conn: &'a Connection,
    query: &'a TranscriptQuery,
    scope: Option<&'a TranscriptScope>,
    target: Option<Target<'a>>,
    read: Read,
    groups: Vec<Ranked>,
    by_workspace: BTreeMap<WorkspaceId, usize>,
    /// By the corpus's slot for each chat.
    places: Vec<Place>,
}

columns! { struct Where {
    workspace = "w.id", status = "w.status", project = "w.project_id",
    drops = "EXISTS(SELECT 1 FROM events INDEXED BY events_by_kind WHERE session_id=s.id AND kind='prompt_dropped')"
} }

impl<'a> Tally<'a> {
    pub(super) fn new(
        conn: &'a Connection,
        query: &'a TranscriptQuery,
        scope: Option<&'a TranscriptScope>,
        target: Option<Target<'a>>,
        read: Read,
    ) -> Self {
        Self { conn, query, scope, target, read, groups: Vec::new(), by_workspace: BTreeMap::new(), places: Vec::new() }
    }

    pub(super) fn read(&mut self, corpus: &mut Corpus, missing: &mut Vec<i64>) -> Result<()> {
        self.read.check()?;
        for row in messages(self.conn, missing)? {
            if let Some(entry) = corpus.keep(&row) {
                self.consider(entry)?;
            }
        }
        missing.clear();
        Ok(())
    }

    pub(super) fn consider(&mut self, entry: Entry<'_>) -> Result<()> {
        self.read.check()?;
        let Place::In { group, drops } = self.place(&entry)? else { return Ok(()) };
        if self.target.is_some_and(|t| entry.at_ms > t.newest_ms) {
            return Ok(());
        }
        let Some(found) = self.query.in_message(entry.text) else { return Ok(()) };
        // A prompt can be dropped, and an answer replaced, after it has been indexed.
        if entry.prompt && (entry.question || drops) && dropped(self.conn, entry.chat, entry.seq, entry.question)? {
            return Ok(());
        }
        let Some(group) = self.groups.get_mut(group) else { return Ok(()) };
        group.best = if group.summary.count == 0 { found.rank } else { group.best.min(found.rank) };
        group.summary.count += 1;
        group.summary.newest_ms = group.summary.newest_ms.max(entry.at_ms);
        if self.target.is_some() {
            // Include spare vector capacity.
            self.read.spend(2 * size_of::<Hit>() + entry.chat.as_str().len())?;
            let hit = SearchPosition { chat: entry.chat.clone(), at_ms: entry.at_ms, seq: entry.seq };
            group.hits.push((found.rank, Reverse(hit)));
        }
        Ok(())
    }

    fn place(&mut self, entry: &Entry<'_>) -> Result<Place> {
        let slot = entry.chat_slot;
        if self.places.len() <= slot {
            self.places.resize(slot + 1, Place::Unknown);
        }
        if let Place::Unknown = self.places[slot] {
            self.places[slot] = self.find(entry.chat)?;
        }
        Ok(self.places[slot])
    }

    fn find(&mut self, chat: &SessionId) -> Result<Place> {
        let c = Where::at(0);
        let sql = format!(
            "SELECT {} FROM sessions s JOIN workspaces w ON w.id=s.workspace_id WHERE s.id=?1",
            <Where as Columns>::LIST
        );
        let found = self.conn.prepare_cached(&sql)?.query_row([chat.as_str()], |row| {
            let workspace = WorkspaceId::from(row.at::<String>(c.workspace)?);
            let project = ProjectId::from(row.at::<String>(c.project)?);
            Ok((workspace, text_at::<WorkspaceStatus>(row, c.status)?, project, row.at::<bool>(c.drops)?))
        });
        let Some((workspace, status, project, drops)) = found.optional()? else { return Ok(Place::Outside) };
        let listed = self
            .scope
            .is_none_or(|s| s.archive.lists(status) && s.project_id.as_ref().is_none_or(|wanted| wanted == &project));
        if !listed || self.target.is_some_and(|t| t.workspace != &workspace) {
            return Ok(Place::Outside);
        }
        if let Some(group) = self.by_workspace.get(&workspace) {
            return Ok(Place::In { group: *group, drops });
        }
        // Include the map entry for each workspace.
        self.read.spend(2 * workspace.as_str().len() + size_of::<Ranked>() + 256)?;
        let group = self.groups.len();
        self.by_workspace.insert(workspace.clone(), group);
        self.groups.push(Ranked {
            archived: ArchiveFilter::Only.lists(status),
            best: Rank::default(),
            summary: TranscriptGroup { workspace, count: 0, newest_ms: i64::MIN },
            hits: Vec::new(),
        });
        Ok(Place::In { group, drops })
    }

    pub(super) fn finish(mut self) -> Result<Vec<Ranked>> {
        self.groups.retain(|g| g.summary.count > 0);
        self.groups.sort_by(|a, b| {
            let order = |g: &Ranked| (g.archived, g.best, Reverse(g.summary.newest_ms));
            order(a).cmp(&order(b)).then_with(|| a.summary.workspace.cmp(&b.summary.workspace))
        });
        for group in &mut self.groups {
            self.read.check()?;
            group.hits.sort_unstable();
        }
        Ok(self.groups)
    }
}

impl Ranked {
    pub(super) fn position(&self, offset: u64) -> Option<&SearchPosition> {
        let (_, Reverse(hit)) = self.hits.get(usize::try_from(offset).ok()?)?;
        Some(hit)
    }
}
