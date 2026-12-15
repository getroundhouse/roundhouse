use std::time::Duration;

use github::{Leaving, PullRequestsAsk, PullRequestsRead, SummaryRead};
use protocol::model::{GithubRepositoryName, GithubToken, IssueNumber, Reference};

use super::super::Hub;
use crate::github_cache::Item;
use crate::hub::pull_requests::ReadsAs;
use crate::jobs;

/// How long a branch's rules for required checks, which change seldom, are taken as they were read, rather than read
/// again with every read of pull requests into it, so a change to them reaches waits within this long. *Unconfirmed.*
pub(in crate::hub) const RULES_FRESH_FOR: Duration = Duration::from_mins(10);

impl Hub {
    /// Only requests using the same login can share an answer about access.
    pub(super) async fn read_summaries(
        &self,
        project: Option<&protocol::model::ProjectId>,
        asks: &[(GithubRepositoryName, IssueNumber)],
        fresh_for: Duration,
    ) -> Result<ReadsAs, protocol::client::ApiError> {
        let (reads_as, token) = self.reading_as(project)?;
        let items: Vec<Item> = asks.iter().map(|(repository, number)| Item::new(repository, *number)).collect();
        let (mine, theirs) = self.github_cache.claim(&items, &reads_as.0, fresh_for);
        if let Some(mine) = mine {
            let mut reading: Vec<(GithubRepositoryName, IssueNumber)> = Vec::new();
            for (ask, item) in asks.iter().zip(&items) {
                if mine.items().contains(item) && !reading.iter().any(|read| Item::new(&read.0, read.1) == *item) {
                    reading.push(ask.clone());
                }
            }
            let began_ms = self.now_ms();
            let read = self.summaries_from_github(&reads_as, &token, &reading).await;
            self.keep_summaries(&reads_as, read, began_ms).await;
            // Only now, so an ask that waited on these finds what was kept.
            drop(mine);
        }
        if !theirs.is_empty() {
            jobs::step("waiting for another read of the same issues and pull requests");
            for mut read in theirs {
                // It's over once what tells of it is dropped, which is all `changed` waits for.
                let _ = read.changed().await;
            }
        }
        Ok(reads_as)
    }

    /// Skips the rules of branches the cache has read within [`RULES_FRESH_FOR`], which it gives each ask as known.
    pub(in crate::hub) async fn read_pull_requests(
        &self,
        reads_as: &ReadsAs,
        token: &GithubToken,
        mut asks: Vec<PullRequestsAsk>,
        leaving: Leaving,
    ) -> PullRequestsRead {
        for ask in &mut asks {
            ask.known_rules = self.github_cache.rules_of(&ask.repository, RULES_FRESH_FOR);
        }
        let began_ms = self.now_ms();
        let mut read = self.github.read_pull_requests(token, asks, leaving).await;
        self.keep_read_summaries(reads_as, std::mem::take(&mut read.summaries), began_ms).await;
        let rules: Vec<_> = std::mem::take(&mut read.rules)
            .into_iter()
            .map(|read| (read.repository, read.branch, read.rules))
            .collect();
        let pulls = std::mem::take(&mut read.facets);
        let cache = self.github_cache.clone();
        let kept = tokio::task::spawn_blocking(move || {
            if !rules.is_empty() {
                cache.keep_rules(rules, began_ms);
            }
            if !pulls.is_empty() {
                cache.keep_pulls(pulls);
            }
        });
        if let Err(error) = kept.await {
            tracing::warn!(name: "github.pull_requests_unkept", %error, "Couldn't keep what was read of pull requests");
        }
        read
    }

    /// Keeps in the cache what was read of each summary, so a chip of one says what the bar's read, or a wait's, found.
    async fn keep_read_summaries(&self, reads_as: &ReadsAs, summaries: Vec<SummaryRead>, began_ms: i64) {
        let read = summaries
            .into_iter()
            .filter_map(|SummaryRead { repository, number, summary }| {
                let number = IssueNumber::try_from(number.get()).ok()?;
                Some((Item::new(&repository, number), summary.map(Some).map_err(|error| error.message)))
            })
            .collect();
        self.keep_summaries(reads_as, read, began_ms).await;
    }

    async fn keep_summaries(
        &self,
        reads_as: &ReadsAs,
        read: Vec<(Item, Result<Option<Reference>, String>)>,
        began_ms: i64,
    ) {
        if read.is_empty() {
            return;
        }
        let cache = self.github_cache.clone();
        let account = reads_as.0.clone();
        if let Err(error) = tokio::task::spawn_blocking(move || cache.keep_for(Some(&account), read, began_ms)).await {
            tracing::warn!(name: "github.reads_unkept", %error, "Couldn't keep what was read from GitHub");
        }
    }

    async fn summaries_from_github(
        &self,
        reads_as: &ReadsAs,
        token: &GithubToken,
        asks: &[(GithubRepositoryName, IssueNumber)],
    ) -> Vec<(Item, Result<Option<Reference>, String>)> {
        let all_failed = |why: &str| {
            asks.iter().map(|(repository, number)| (Item::new(repository, *number), Err(why.to_string()))).collect()
        };
        if let Err(error) = self.may_read_unasked(reads_as) {
            return all_failed(&error.message);
        }
        jobs::step("waiting for GitHub to answer for issues and pull requests");
        let read = self.github.read_references(token, asks, Leaving::ForOthers).await;
        self.github_said(reads_as, read.rate_limit);
        (asks.iter().zip(read.answers))
            .map(|((repository, number), answer)| {
                (Item::new(repository, *number), answer.map_err(|error| error.message))
            })
            .collect()
    }
}
