use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList, GithubRepositorySeen};
use protocol::client::{ApiError, ErrorCode};
use tokio::time::Instant;
use tracing::warn;

use crate::hub::{Hub, off_thread};

const A_PAGE: usize = 50;

/// The pages read of one account at most, a thousand repositories, so an account that sees a whole enterprise's
/// doesn't hold a person up for minutes. *Unconfirmed.*
const PAGES_AT_MOST: usize = 10;

/// How long what was read stays the answer, so a person searching as they type asks GitHub once, and a repository
/// made on GitHub shows within a minute. *Unconfirmed.*
const FRESH_FOR: Duration = Duration::from_mins(1);

#[derive(Default)]
pub(crate) struct SeenLately(Mutex<Option<(Instant, Arc<Vec<GithubRepositorySeen>>)>>);

impl SeenLately {
    fn fresh(&self) -> Option<Arc<Vec<GithubRepositorySeen>>> {
        let held = self.0.lock();
        let (read_at, seen) = held.as_ref()?;
        (read_at.elapsed() < FRESH_FOR).then(|| Arc::clone(seen))
    }
}

impl Hub {
    /// `Unavailable` with no account to ask as, or when GitHub fails for every one, and `InvalidRequest` for a start no
    /// page gave.
    pub(crate) async fn github_repository_list(
        &self,
        asked: GithubRepositoryList,
    ) -> Result<GithubRepositories, ApiError> {
        let start = match asked.after.as_deref() {
            Some(after) => after.parse::<usize>().map_err(|_| {
                ApiError::new(ErrorCode::InvalidRequest, "that isn't where a page of repositories starts")
            })?,
            None => 0,
        };
        let seen = self.every_account_sees().await?;
        let search = asked.search.trim().to_lowercase();
        let matching: Vec<&GithubRepositorySeen> =
            seen.iter().filter(|seen| seen.repository.as_str().to_lowercase().contains(&search)).collect();
        let repositories = matching.iter().skip(start).take(A_PAGE).map(|seen| (*seen).clone()).collect();
        let after = (matching.len() > start + A_PAGE).then(|| (start + A_PAGE).to_string());
        Ok(GithubRepositories { repositories, after })
    }

    async fn every_account_sees(&self) -> Result<Arc<Vec<GithubRepositorySeen>>, ApiError> {
        if let Some(seen) = self.repositories_seen.fresh() {
            return Ok(seen);
        }
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let readers = off_thread(move || logins.readers(clock.now_ms())).await?;
        if readers.is_empty() {
            let message = "no GitHub account is connected to list repositories as; connect one in Settings first";
            return Err(ApiError::new(ErrorCode::Unavailable, message));
        }
        let mut seen: BTreeMap<String, GithubRepositorySeen> = BTreeMap::new();
        let mut pictures = BTreeMap::new();
        let mut failed = None;
        for (account, token) in &readers {
            let mut after = None;
            for _ in 0..PAGES_AT_MOST {
                let page = match self.github.repositories_seen(token, after.as_deref()).await {
                    Ok(page) => page,
                    Err(e) => {
                        warn!(
                            name: "github.repositories_unlisted",
                            account = %account,
                            error = e.message,
                            "Couldn't list the repositories a GitHub account can see"
                        );
                        failed = Some(e);
                        break;
                    }
                };
                for github::Seen { found, private, picture } in page.repositories {
                    if let Some(url) = picture {
                        pictures.insert(protocol::model::GithubUsername::from(found.said.repository.owner()), url);
                    }
                    let key = format!("{}\0{}", found.said.repository.as_str().to_lowercase(), found.id);
                    let entry = seen.entry(key).or_insert_with(|| GithubRepositorySeen {
                        id: found.id,
                        repository: found.said.repository,
                        private,
                        seen_by: Vec::new(),
                    });
                    entry.seen_by.push(account.clone());
                }
                after = page.next;
                if after.is_none() {
                    break;
                }
            }
        }
        if seen.is_empty()
            && let Some(e) = failed
        {
            return Err(ApiError::new(ErrorCode::Unavailable, e.message));
        }
        for (owner, url) in pictures {
            self.observation_read::<crate::hub::GithubOwnerPicture>(owner, url, self.now_ms()).await;
        }
        let seen = Arc::new(seen.into_values().collect::<Vec<_>>());
        *self.repositories_seen.0.lock() = Some((Instant::now(), Arc::clone(&seen)));
        Ok(seen)
    }
}
