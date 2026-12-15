//! Keep the latest reference once. Whether GitHub showed it, and when to ask again, belongs to each account.
use std::collections::HashMap;

use protocol::model::{GithubAccountId, Reference, ReferenceRead};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::file::Row;
use super::keys::{Facet, Item, Subject};

pub(crate) struct KeptSummary {
    /// What GitHub said of it, or `None` where it said there's none to be seen.
    pub(crate) found: Option<Reference>,
    pub(crate) read_at_ms: i64,
    /// Whether the read after that failed, so it's what was known before.
    pub(crate) failed_since: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "found", rename_all = "snake_case")]
enum Said {
    Found {
        reference: Box<Reference>,
    },
    /// There's no such issue or pull request that can be seen.
    Missing,
}

impl From<Option<Reference>> for Said {
    fn from(found: Option<Reference>) -> Self {
        found.map_or(Self::Missing, |reference| Self::Found { reference: Box::new(reference) })
    }
}

impl Said {
    fn row(&self, item: &Item, read_at_ms: i64) -> Option<Row> {
        let said = serde_json::to_string(self)
            .inspect_err(|error| {
                warn!(
                    name: "github_cache.unencoded",
                    %error,
                    "Couldn't write what GitHub said for the cache's file"
                );
            })
            .ok()?;
        Some(Row { subject: Subject::Item(item.clone()), facet: Facet::Summary, said, read_at_ms })
    }
}

#[derive(Default)]
pub(super) struct Kept {
    pub(super) asked_at_ms: i64,
    said: Option<Said>,
    said_at_ms: i64,
    by: Option<GithubAccountId>,
    access: HashMap<GithubAccountId, Attempt>,
}

#[derive(Default)]
struct Attempt {
    read_at_ms: i64,
    visibility: Option<Visibility>,
    failure: Option<String>,
}

enum Visibility {
    Found,
    Missing,
}

impl Kept {
    /// The file keeps the last answer for display. A new hub checks access on the first ask by each account.
    pub(super) fn load(said: &str, read_at_ms: i64) -> Option<Self> {
        let said = serde_json::from_str(said).ok()?;
        Some(Self { said: Some(said), said_at_ms: read_at_ms, asked_at_ms: read_at_ms, ..Self::default() })
    }

    pub(super) fn read_at(&self, account: &GithubAccountId) -> Option<i64> {
        self.access.get(account).map(|attempt| attempt.read_at_ms)
    }

    pub(super) fn record(
        &mut self,
        item: &Item,
        account: Option<&GithubAccountId>,
        result: Result<Option<Reference>, String>,
        read_at_ms: i64,
    ) -> Option<Row> {
        if let Some(id) = account {
            let attempt = self.access.entry(id.clone()).or_default();
            if attempt.read_at_ms > read_at_ms {
                return None;
            }
            attempt.read_at_ms = read_at_ms;
            match result.as_ref() {
                Ok(found) => {
                    attempt.failure = None;
                    attempt.visibility = Some(if found.is_some() { Visibility::Found } else { Visibility::Missing });
                }
                Err(why) => {
                    attempt.failure = Some(why.clone());
                    return None;
                }
            }
        }
        let found = result.ok()?;
        // A 404 can mean the reader lacks permission. A successful read from another account still applies,
        // even if it began before the 404.
        match &self.said {
            Some(Said::Found { .. }) if found.is_none() || self.said_at_ms > read_at_ms => return None,
            Some(Said::Missing) if found.is_none() && self.said_at_ms > read_at_ms => return None,
            _ => {}
        }
        let said = Said::from(found);
        self.by = account.cloned();
        self.said_at_ms = read_at_ms;
        let row = said.row(item, read_at_ms);
        self.said = Some(said);
        row
    }

    /// A miss or failure by a different account tells subscribers nothing about the shared summary.
    pub(super) fn read_by(&self, account: Option<&GithubAccountId>) -> bool {
        self.by.as_ref() == account
    }

    pub(super) fn found(&self) -> Option<&Reference> {
        match self.said.as_ref()? {
            Said::Found { reference } => Some(reference),
            Said::Missing => None,
        }
    }

    pub(super) fn summary(&self) -> Option<KeptSummary> {
        self.said.as_ref()?;
        let source = self.by.as_ref().and_then(|by| self.access.get(by));
        let failed_since = source.is_some_and(|a| {
            a.failure.is_some() || (matches!(a.visibility, Some(Visibility::Missing)) && self.found().is_some())
        });
        Some(KeptSummary { found: self.found().cloned(), read_at_ms: self.said_at_ms, failed_since })
    }

    pub(super) fn answer(&self, account: &GithubAccountId) -> Option<ReferenceRead> {
        let attempt = self.access.get(account)?;
        Some(match attempt.visibility {
            Some(Visibility::Found) => ReferenceRead::Found { reference: Box::new(self.found()?.clone()) },
            Some(Visibility::Missing) => ReferenceRead::Missing,
            None => ReferenceRead::Unread { message: attempt.failure.clone()? },
        })
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by: i64) {
        self.said_at_ms -= by;
        self.asked_at_ms -= by;
        for attempt in self.access.values_mut() {
            attempt.read_at_ms -= by;
        }
        if let Some(Said::Found { reference }) = &mut self.said {
            match &mut **reference {
                Reference::Issue(issue) => issue.summary.read_at_ms -= by,
                Reference::PullRequest(pull_request) => pull_request.summary.read_at_ms -= by,
                Reference::Unknown => {}
            }
        }
    }
}
