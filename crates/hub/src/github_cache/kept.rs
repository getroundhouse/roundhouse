use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use github::{FacetsRead, Rules, RulesRead};
use parking_lot::Mutex;
use protocol::model::{
    BranchName, GithubAccountId, GithubRepositoryName, PrState, PullRequest, PullRequestLink, Reference, ReferenceRead,
};
use tokio::sync::{broadcast, watch};
use tracing::warn;

use super::file::GithubFile;
use super::keys::{BranchOf, Item};
use super::pulls::Records;
use super::stacks::StackDetail;
use super::summary::KeptSummary;
use super::told::{Told, Update};
use crate::cache_file::CacheFile;
use crate::clock::Clock;

/// How long the cache keeps what nothing has asked for since, in memory and in its file, so it doesn't keep everything
/// any chat ever named, but still has what was shown before a restart, or a weekend away. *Unconfirmed.*
pub(super) const KEPT_FOR: Duration = Duration::from_hours(24 * 7);

pub(crate) struct GithubCache {
    records: Mutex<Records>,
    /// Each with what tells an ask that wants it too that the read is over, however it ended, so the ask waits for its
    /// answer rather than asking GitHub again.
    reading: Mutex<HashMap<(Item, GithubAccountId), watch::Receiver<()>>>,
    /// Only writers take this lock. They apply updates to memory and SQLite in the same order.
    writer: Mutex<GithubFile>,
    clock: Clock,
    pub(super) told: broadcast::Sender<Told>,
}

/// Dropping it, as the ask ends, however it ends, tells those waiting for them that they're over.
pub(crate) struct Reading<'a> {
    cache: &'a GithubCache,
    account: GithubAccountId,
    items: Vec<Item>,
    _over: watch::Sender<()>,
}

impl Reading<'_> {
    pub(crate) fn items(&self) -> &[Item] {
        &self.items
    }
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        let mut reading = self.cache.reading.lock();
        for item in self.items.drain(..) {
            reading.remove(&(item, self.account.clone()));
        }
    }
}

impl GithubCache {
    /// Opens the cache with what it kept from before that's still to be kept.
    pub(crate) fn open(file: Arc<CacheFile>, clock: Clock) -> Self {
        let file = GithubFile::new(file);
        let since_ms = clock.now_ms().saturating_sub(millis(KEPT_FOR));
        let rows = file.load(since_ms).unwrap_or_else(|error| {
            warn!(
                name: "github_cache.unread",
                %error,
                "Couldn't read what was last read from GitHub from the cache's file"
            );
            Vec::new()
        });
        let mut records = Records::default();
        for row in rows {
            records.load(&row);
        }
        let told = broadcast::Sender::new(super::told::KEPT_TOLD);
        Self {
            records: Mutex::new(records),
            reading: Mutex::new(HashMap::new()),
            writer: Mutex::new(file),
            clock,
            told,
        }
    }

    /// Each once: those this ask is to read itself, which no other is reading, and the reads by other asks of the rest,
    /// to wait for.
    pub(crate) fn claim(
        &self,
        items: &[Item],
        account: &GithubAccountId,
        fresh_for: Duration,
    ) -> (Option<Reading<'_>>, Vec<watch::Receiver<()>>) {
        let now_ms = self.clock.now_ms();
        let records = self.records.lock();
        let mut reading = self.reading.lock();
        let (over, waiting) = watch::channel(());
        let (mut mine, mut theirs) = (Vec::new(), Vec::new());
        for item in items {
            let fresh = records
                .items
                .get(item)
                .and_then(|k| k.read_at(account))
                .is_some_and(|at| now_ms - at < millis(fresh_for));
            if fresh || mine.contains(item) {
                continue;
            }
            if let Some(read) = reading.get(&(item.clone(), account.clone())) {
                theirs.push(read.clone());
            } else {
                reading.insert((item.clone(), account.clone()), waiting.clone());
                mine.push(item.clone());
            }
        }
        let mine =
            (!mine.is_empty()).then(|| Reading { cache: self, account: account.clone(), items: mine, _over: over });
        (mine, theirs)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn keep(&self, read: Vec<(Item, Result<Option<Reference>, String>)>, read_at_ms: i64) {
        self.keep_for(None, read, read_at_ms);
    }

    pub(crate) fn keep_for(
        &self,
        account: Option<&GithubAccountId>,
        read: Vec<(Item, Result<Option<Reference>, String>)>,
        read_at_ms: i64,
    ) {
        self.keep_read(account, read, read_at_ms, Vec::new(), Vec::new());
    }

    /// Blocks on the file. Readers can use the new values while the write is in progress.
    pub(crate) fn keep_read(
        &self,
        account: Option<&GithubAccountId>,
        read: Vec<(Item, Result<Option<Reference>, String>)>,
        read_at_ms: i64,
        facets: Vec<FacetsRead>,
        rules: Vec<RulesRead>,
    ) {
        let writer = self.writer.lock();
        let now_ms = self.clock.now_ms();
        let mut forgotten = Vec::new();
        let mut update = Update::default();
        {
            let mut records = self.records.lock();
            records.forget_unasked(now_ms, &mut forgotten);
            for rule in rules {
                update.rows.extend(records.rules.keep(rule, read_at_ms, now_ms));
            }
            for (item, said) in read {
                let kept = records.items.entry(item.clone()).or_default();
                kept.asked_at_ms = Some(now_ms);
                kept.record(&item, account, said, read_at_ms, &mut update);
                if kept.read_by(account) {
                    update.told.kept.insert(item);
                }
            }
            records.keep(facets, &mut update);
        }
        if let Err(error) = writer.keep(&forgotten, &update.rows) {
            warn!(name: "github_cache.unkept", %error, "Couldn't keep what was read from GitHub in the cache's file");
        }
        self.tell(update.told, &forgotten);
    }

    /// Each facet read within `fresh_for`, and its checks of the head its summary is at, judged by its branch's rules
    /// read within `rules_fresh_for`. Counts as its being asked about. `None` where any is older or isn't kept, or
    /// there are no rules for an open one's checks.
    pub(crate) fn fresh_pull_request(
        &self,
        item: &Item,
        fresh_for: Duration,
        rules_fresh_for: Duration,
    ) -> Option<PullRequest> {
        self.known(item, StackDetail::Members, Some(fresh_for), rules_fresh_for)
    }

    pub(crate) fn linked_state(&self, link: &PullRequestLink) -> Option<PrState> {
        let item = Item::new(&link.repository, link.number);
        self.records.lock().items.get_mut(&item)?.linked(&link.url, self.clock.now_ms())?.state
    }

    pub(crate) fn has_details(&self, link: &PullRequestLink) -> bool {
        let item = Item::new(&link.repository, link.number);
        self.records.lock().has_details(&item, &link.url, self.clock.now_ms())
    }

    /// Includes whatever is known, however old. A push leaves checks unknown until the new head is read.
    pub(crate) fn pull_request(&self, item: &Item) -> Option<PullRequest> {
        self.known(item, StackDetail::Members, None, Duration::MAX)
    }

    pub(crate) fn pull_request_without_members(&self, item: &Item) -> Option<PullRequest> {
        self.known(item, StackDetail::Dependencies, None, Duration::MAX)
    }

    fn known(
        &self,
        item: &Item,
        detail: StackDetail,
        fresh_for: Option<Duration>,
        rules_fresh_for: Duration,
    ) -> Option<PullRequest> {
        let now_ms = self.clock.now_ms();
        let mut records = self.records.lock();
        let pr = records.known(item, detail, now_ms, fresh_for)?;
        if pr.checks.is_none() {
            return Some(pr.observe(None));
        }
        let rules = pr.stack.as_ref().and_then(|stack| {
            let key = BranchOf::new(&pr.repository, stack.said.destination.clone());
            records.rules.for_branch(&key, rules_fresh_for, now_ms)
        });
        drop(records);
        if fresh_for.is_some() && rules.is_none() && pr.summary.said.state == PrState::Open {
            return None;
        }
        Some(pr.observe(rules.as_ref()))
    }

    pub(crate) fn rules_of(&self, repository: &GithubRepositoryName, fresh_for: Duration) -> Vec<(BranchName, Rules)> {
        self.records.lock().rules.known(repository, fresh_for, self.clock.now_ms())
    }

    #[cfg(test)]
    pub(crate) fn keep_rules(&self, read: Vec<(GithubRepositoryName, BranchName, Rules)>, read_at_ms: i64) {
        let rules = read.into_iter().map(|(repository, branch, rules)| RulesRead { repository, branch, rules });
        self.keep_read(None, Vec::new(), read_at_ms, Vec::new(), rules.collect());
    }

    /// Doesn't count as its being asked about, so what works out what's sent of it from this keeps nothing longer than
    /// [`KEPT_FOR`].
    pub(crate) fn summary_kept(&self, item: &Item) -> Option<KeptSummary> {
        self.records.lock().items.get(item)?.summary()
    }

    pub(crate) fn summary_for(&self, item: &Item, account: &GithubAccountId) -> Option<ReferenceRead> {
        let mut records = self.records.lock();
        let kept = records.items.get_mut(item)?;
        kept.asked_at_ms = Some(self.clock.now_ms());
        kept.answer(account)
    }

    #[cfg(test)]
    pub(crate) fn summary(&self, item: &Item) -> Option<ReferenceRead> {
        let mut records = self.records.lock();
        let kept = records.items.get_mut(item)?;
        kept.asked_at_ms = Some(self.clock.now_ms());
        Some(match kept.summary()?.found {
            Some(reference) => ReferenceRead::Found { reference: Box::new(reference) },
            None => ReferenceRead::Missing,
        })
    }

    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        self.records.lock().age(millis(by));
    }
}

/// `duration` in milliseconds, or the most there are.
pub(super) fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[test]
fn a_busy_file_keeps_writes_in_order_while_readers_can_see_the_accepted_update() {
    use super::tests::{facets, item, open, project, pull_request, summary_of};
    use crate::store::now_ms;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("github-cache.db");
    let file = Arc::new(CacheFile::open(&path, &[&super::PART]));
    let cache = GithubCache::open(file.clone(), Clock::system());
    let mut changes = cache.changes();
    let now = now_ms();
    let first = pull_request(7, now);
    let mut next = pull_request(7, now + 1);
    next.summary.said.about.body = "Revised".into();
    next.summary.said.state = PrState::Merged;
    let keep = |pr: &PullRequest| {
        let read_at_ms = pr.summary.read_at_ms;
        let read = vec![(item(7), Ok(Some(summary_of(pr))))];
        let pull = FacetsRead { repository: project(), number: pr.number, facets: facets(pr), read_at_ms };
        let rule = RulesRead { repository: project(), branch: "main".into(), rules: Rules::default() };
        cache.keep_read(None, read, read_at_ms, vec![pull], vec![rule]);
    };

    std::thread::scope(|scope| {
        file.with(&super::PART, |_| {
            scope.spawn(|| keep(&first));
            waiting::thread::wait("the first PR to be readable before the file is free", || {
                cache.records.try_lock().is_some_and(|records| records.items.contains_key(&item(7)))
            });
            assert!(cache.writer.is_locked());
            let visible = cache.fresh_pull_request(&item(7), Duration::MAX, Duration::MAX).unwrap();
            assert_eq!(visible.said(), first.said());
            assert!(changes.is_empty());
            scope.spawn(|| keep(&next));
            Ok(())
        })
        .unwrap()
        .unwrap();
    });

    assert_eq!(changes.try_recv().unwrap().kept.len(), 1);
    assert_eq!(changes.try_recv().unwrap().kept.len(), 1);
    assert!(changes.is_empty());
    let latest = cache.pull_request(&item(7)).unwrap();
    assert_eq!(latest.said(), next.said());
    drop(cache);
    drop(file);
    assert_eq!(open(&path).pull_request(&item(7)), Some(latest));
}
