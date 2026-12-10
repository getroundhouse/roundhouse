//! Wall-clock time for the hub and its store, pinnable in tests so deterministic fixtures stay stable.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

/// System wall clock in production, or a pinned millisecond timestamp when created with [`Clock::fixed`].
#[derive(Clone, Default, Debug)]
pub struct Clock(Option<Arc<AtomicI64>>);

impl Clock {
    pub const fn system() -> Self {
        Self(None)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn fixed(ms: i64) -> Self {
        Self(Some(Arc::new(AtomicI64::new(ms))))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn set(&self, ms: i64) {
        if let Some(fixed) = &self.0 {
            fixed.store(ms, Ordering::SeqCst);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn advance(&self, by_ms: i64) -> i64 {
        match &self.0 {
            Some(fixed) => fixed.fetch_add(by_ms, Ordering::SeqCst).saturating_add(by_ms),
            None => crate::store::now_ms(),
        }
    }

    pub fn now_ms(&self) -> i64 {
        match &self.0 {
            Some(fixed) => fixed.load(Ordering::SeqCst),
            None => crate::store::now_ms(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use github::{Github, GithubConfig};
    use protocol::Build;
    use protocol::client::HubStart;
    use protocol::model::{About, GithubRepositoryName, Issue, IssueNumber, IssueState, IssueSummary, Read, Reference};
    use providers::local::{LocalConfig, LocalProvider};

    use super::*;
    use crate::cache_file::CacheFile;
    use crate::github_cache::{GithubCache, Item};
    use crate::hub::{Hub, HubDirs};
    use crate::machine_environment::MachineEnvironment;
    use crate::provider_set::ProviderSet;
    use crate::store::Store;
    use crate::timers::Timers;

    #[test]
    fn hub_starts_in_memory_with_pinned_clock() {
        let pinned = 1_700_000_000_000;
        let clock = Clock::fixed(pinned);
        let store = Arc::new(Store::in_memory(clock.clone()).unwrap());
        let nowhere = PathBuf::from("/nonexistent/in-memory-hub");
        let local = Arc::new(LocalProvider::new(LocalConfig {
            worker_exe: nowhere.join("no-worker"),
            instances_dir: nowhere.join("instances"),
            workspaces_root: nowhere.join("workspaces"),
            clones_dir: nowhere.join("clones"),
            worker_logs_dir: nowhere.join("worker-logs"),
            environment: process::Environment::NONE,
            dials: false,
            hub_address_file: None,
        }));
        let github = Github::new(GithubConfig::at(format!("{}/", fetching::serving::NOWHERE)));
        let hub = Hub::new(
            Build::UNSTAMPED,
            store,
            HubDirs::in_memory(),
            ProviderSet::only(local),
            github,
            MachineEnvironment::only(&[]),
            Vec::new(),
            HubStart::ByHand,
            Timers::DEFAULT,
        );

        assert_eq!(hub.status().started_at_ms, pinned);
        assert_eq!(hub.now_ms(), pinned);
        clock.advance(5_000);
        assert_eq!(hub.now_ms(), pinned + 5_000);
    }

    #[test]
    fn github_cache_follows_pinned_clock_in_memory() {
        // A historical timestamp far in the past, like a deterministic gallery fixture.
        let pinned = 1_700_000_000_000;
        let clock = Clock::fixed(pinned);
        let cache = GithubCache::open(Arc::new(CacheFile::in_memory_alone()), clock.clone());
        let repo = GithubRepositoryName::named("getroundhouse/roundhouse");
        let number = IssueNumber::try_from(42).unwrap();
        let item = Item::new(&repo, number);
        let issue = Reference::Issue(Issue {
            repository: repo,
            number,
            summary: Read {
                said: IssueSummary {
                    about: About {
                        url: "https://github.com/getroundhouse/roundhouse/issues/42".into(),
                        title: "Pinned clock test".into(),
                        author: Some("ada".into()),
                        opened_at_ms: pinned,
                        comments: 0,
                        labels: Vec::new(),
                        body: String::new(),
                    },
                    state: IssueState::Open,
                },
                read_at_ms: pinned,
            },
        });
        cache.keep(vec![(item.clone(), Ok(Some(issue)))], pinned);
        assert!(
            cache.summary_kept(&item).is_some(),
            "historical pinned timestamp must not be pruned by system wall clock"
        );

        // Advancing past KEPT_FOR (30 days) prunes unasked entries on the next write.
        let thirty_one_days_ms = i64::try_from(Duration::from_hours(31 * 24).as_millis()).unwrap();
        clock.advance(thirty_one_days_ms);
        cache.keep(Vec::new(), clock.now_ms());
        assert!(cache.summary_kept(&item).is_none());
    }
}
