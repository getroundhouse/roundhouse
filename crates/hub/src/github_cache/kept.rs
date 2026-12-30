use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use github::{Checks, FacetsRead, PullFacets, Rules};
use parking_lot::Mutex;
use protocol::model::{
    BranchName, GithubAccountId, GithubRepositoryName, IssueNumber, PrState, PullRequest, PullRequestLink, Read,
    Reference, ReferenceRead,
};
use tokio::sync::{broadcast, watch};
use tracing::warn;

use super::file::{GithubFile, Row};
use super::keys::{BranchOf, Facet, Item, Subject};
use super::pulls::KeptPulls;
use super::rules::KeptRules;
use super::summary::{Kept, KeptSummary};
use super::told::Told;
use crate::cache_file::CacheFile;
use crate::clock::Clock;

/// How long the cache keeps what nothing has asked for since, in memory and in its file, so it doesn't keep everything
/// any chat ever named, but still has what was shown before a restart, or a weekend away. *Unconfirmed.*
pub(super) const KEPT_FOR: Duration = Duration::from_hours(24 * 7);

pub(crate) struct GithubCache {
    items: Mutex<HashMap<Item, Kept>>,
    /// Each with what tells an ask that wants it too that the read is over, however it ended, so the ask waits for its
    /// answer rather than asking GitHub again.
    reading: Mutex<HashMap<(Item, GithubAccountId), watch::Receiver<()>>>,
    rules: KeptRules,
    pulls: KeptPulls,
    file: GithubFile,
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
        let (mut items, rules, pulls) = (HashMap::new(), KeptRules::default(), KeptPulls::default());
        for row in rows {
            rules.load(&row);
            pulls.load(&row);
            let Row { subject: Subject::Item(item), facet: Facet::Summary, said, read_at_ms } = row else { continue };
            if let Some(kept) = Kept::load(&said, read_at_ms) {
                items.insert(item, kept);
            }
        }
        let told = broadcast::Sender::new(super::told::KEPT_TOLD);
        Self { items: Mutex::new(items), reading: Mutex::new(HashMap::new()), rules, pulls, file, clock, told }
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
        let kept = self.items.lock();
        let mut reading = self.reading.lock();
        let (over, waiting) = watch::channel(());
        let (mut mine, mut theirs) = (Vec::new(), Vec::new());
        for item in items {
            let fresh =
                kept.get(item).and_then(|k| k.read_at(account)).is_some_and(|at| now_ms - at < millis(fresh_for));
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
        let now_ms = self.clock.now_ms();
        let forgotten = self.forget_unasked(now_ms);
        let mut rows = Vec::new();
        let mut told = Vec::new();
        {
            let mut items = self.items.lock();
            for (item, said) in read {
                let kept = items.entry(item.clone()).or_default();
                kept.asked_at_ms = now_ms;
                rows.extend(kept.record(&item, account, said, read_at_ms));
                if kept.read_by(account) {
                    told.push(item);
                }
            }
        }
        self.write(&forgotten, &rows);
        self.tell(told, &forgotten);
    }

    fn write(&self, forgotten: &[(Subject, Facet)], rows: &[Row]) {
        if let Err(error) = self.file.keep(forgotten, rows) {
            warn!(name: "github_cache.unkept", %error, "Couldn't keep what was read from GitHub in the cache's file");
        }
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
        let now_ms = self.clock.now_ms();
        let pull_request = self.pull_request_summary(item, now_ms, Clone::clone)?;
        if now_ms - pull_request.summary.read_at_ms >= millis(fresh_for) {
            return None;
        }
        let past = self.pulls.fresh(item, &pull_request.said().head, fresh_for, now_ms)?;
        let pull_request = PullRequest { history: past.history, stack: past.stack, ..pull_request };
        let rules = self.rules_into(&pull_request, rules_fresh_for);
        // A merged or closed one has no checks to judge, so it needs none.
        if rules.is_none() && pull_request.said().state == PrState::Open {
            return None;
        }
        Some(judged(pull_request, past.checks?, rules.as_ref()))
    }

    pub(crate) fn linked_state(&self, link: &PullRequestLink) -> Option<PrState> {
        let item = Item::new(&link.repository, link.number);
        self.pull_request_summary(&item, self.clock.now_ms(), |pr| {
            (pr.said().about.url == link.url).then_some(pr.said().state)
        })?
    }

    /// Archived workspaces with only a summary or checks from before a push need a full read.
    pub(crate) fn has_details(&self, link: &PullRequestLink) -> bool {
        let item = Item::new(&link.repository, link.number);
        let now_ms = self.clock.now_ms();
        let head = self.pull_request_summary(&item, now_ms, |pr| {
            (pr.said().about.url == link.url).then(|| pr.said().head.clone())
        });
        head.flatten().is_some_and(|head| self.pulls.complete(&item, &head, now_ms))
    }

    /// The pull request, in whichever facets the cache has however old, but checks of another head than its summary's
    /// are left out, so a push isn't taken for the commit before it. Counts as its being asked about.
    pub(crate) fn pull_request(&self, item: &Item) -> Option<PullRequest> {
        let now_ms = self.clock.now_ms();
        let pull_request = self.pull_request_summary(item, now_ms, Clone::clone)?;
        let past = self.pulls.known(item, &pull_request.said().head, now_ms);
        let pull_request = PullRequest { history: past.history, stack: past.stack, ..pull_request };
        let Some(checks) = past.checks else { return Some(pull_request) };
        let rules = self.rules_into(&pull_request, Duration::MAX);
        Some(judged(pull_request, checks, rules.as_ref()))
    }

    fn rules_into(&self, pull_request: &PullRequest, fresh_for: Duration) -> Option<Rules> {
        let destination = &pull_request.stack_said()?.destination;
        (self.rules_of(&pull_request.repository, fresh_for).into_iter())
            .find(|(branch, _)| branch == destination)
            .map(|(_, rules)| rules)
    }

    /// Counts as its being asked about.
    fn pull_request_summary<T>(&self, item: &Item, now_ms: i64, read: impl FnOnce(&PullRequest) -> T) -> Option<T> {
        let mut items = self.items.lock();
        let kept = items.get_mut(item)?;
        kept.asked_at_ms = now_ms;
        let Reference::PullRequest(pull_request) = kept.found()? else { return None };
        Some(read(pull_request))
    }

    /// Keeps what `read` found, but for one a read begun since has kept. Its summary is kept apart, as a read of
    /// summaries keeps it. Blocks on the file.
    pub(crate) fn keep_pulls(&self, read: Vec<FacetsRead>) {
        let forgotten = self.forget_unasked(self.clock.now_ms());
        let read: Vec<_> = (read.into_iter())
            .filter_map(|FacetsRead { repository, number, facets, read_at_ms }| {
                let number = IssueNumber::try_from(number.get()).ok()?;
                let PullFacets { history, stack, checks, .. } = facets;
                Some((Item::new(&repository, number), history, stack, checks, read_at_ms))
            })
            .collect();
        let told = read.iter().map(|(item, ..)| item.clone()).collect();
        let rows = self.pulls.keep(read);
        self.write(&forgotten, &rows);
        self.tell(told, &forgotten);
    }

    pub(crate) fn rules_of(&self, repository: &GithubRepositoryName, fresh_for: Duration) -> Vec<(BranchName, Rules)> {
        self.rules.known(repository, fresh_for, self.clock.now_ms())
    }

    /// Keeps what `read` found, but for those a read begun since has kept. Blocks on the file.
    pub(crate) fn keep_rules(&self, read: Vec<(GithubRepositoryName, BranchName, Rules)>, read_at_ms: i64) {
        let now_ms = self.clock.now_ms();
        let forgotten = self.forget_unasked(now_ms);
        let read = read.into_iter().map(|(repository, branch, rules)| (BranchOf::new(&repository, branch), rules));
        let rows = self.rules.keep(read.collect(), read_at_ms, now_ms);
        self.write(&forgotten, &rows);
        self.tell(Vec::new(), &forgotten);
    }

    fn forget_unasked(&self, now_ms: i64) -> Vec<(Subject, Facet)> {
        let mut forgotten = self.rules.forget_unasked(now_ms);
        forgotten.extend(self.pulls.forget_unasked(now_ms));
        self.items.lock().retain(|item, kept| {
            let keep = now_ms - kept.asked_at_ms < millis(KEPT_FOR);
            if !keep {
                forgotten.push((Subject::Item(item.clone()), Facet::Summary));
            }
            keep
        });
        forgotten
    }

    /// Doesn't count as its being asked about, so what works out what's sent of it from this keeps nothing longer than
    /// [`KEPT_FOR`].
    pub(crate) fn summary_kept(&self, item: &Item) -> Option<KeptSummary> {
        self.items.lock().get(item)?.summary()
    }

    pub(crate) fn summary_for(&self, item: &Item, account: &GithubAccountId) -> Option<ReferenceRead> {
        let mut items = self.items.lock();
        let kept = items.get_mut(item)?;
        kept.asked_at_ms = self.clock.now_ms();
        kept.answer(account)
    }

    #[cfg(test)]
    pub(crate) fn summary(&self, item: &Item) -> Option<ReferenceRead> {
        let mut items = self.items.lock();
        let kept = items.get_mut(item)?;
        kept.asked_at_ms = self.clock.now_ms();
        Some(match kept.summary()?.found {
            Some(reference) => ReferenceRead::Found { reference: Box::new(reference) },
            None => ReferenceRead::Missing,
        })
    }

    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        for kept in self.items.lock().values_mut() {
            kept.age(millis(by));
        }
        self.rules.age(by);
        self.pulls.age(by);
    }
}

/// `duration` in milliseconds, or the most there are.
pub(super) fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn judged(pull_request: PullRequest, checks: Read<Checks>, rules: Option<&Rules>) -> PullRequest {
    let said = github::judged(checks.said, pull_request.said(), rules);
    PullRequest { checks: Some(Read { said, read_at_ms: checks.read_at_ms }), ..pull_request }
}
