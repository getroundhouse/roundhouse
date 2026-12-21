use serde::{Deserialize, Serialize};

use crate::model::{PullRequest, PullRequestNumber, PullRequestWatch, PullRequestsSnapshot};

/// What an open wait last read. The rest is in its record, as [`PullRequestWatch::recorded`] keeps it, and an ended
/// wait's record keeps its last read too.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WaitRead {
    #[n(1)]
    pub pull_requests: Vec<PullRequest>,
    /// When the read that found them began.
    #[n(2)]
    pub observed_at_ms: i64,
    /// Why the last read after that one failed, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub read_error: Option<String>,
    #[n(4)]
    pub last_attempt_at_ms: i64,
    /// The pull requests that ended it, or that the failed read was of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(5)]
    pub affected: Vec<PullRequestNumber>,
}

impl PullRequestWatch {
    pub fn read(&self) -> WaitRead {
        WaitRead {
            pull_requests: self.snapshot.pull_requests.clone(),
            observed_at_ms: self.snapshot.observed_at_ms,
            read_error: self.read_error.clone(),
            last_attempt_at_ms: self.last_attempt_at_ms,
            affected: self.affected.clone(),
        }
    }

    #[must_use]
    pub fn recorded(&self) -> Self {
        let snapshot = PullRequestsSnapshot { pull_requests: Vec::new(), ..self.snapshot.clone() };
        Self { snapshot, read_error: None, affected: Vec::new(), ..self.clone() }
    }

    #[must_use]
    pub fn with_read(self, read: WaitRead) -> Self {
        let WaitRead { pull_requests, observed_at_ms, read_error, last_attempt_at_ms, affected } = read;
        let snapshot = PullRequestsSnapshot { observed_at_ms, pull_requests, ..self.snapshot };
        Self { snapshot, read_error, last_attempt_at_ms, affected, ..self }
    }
}
