use protocol::client::ApiError;
use protocol::model::{
    BranchName, GithubRepositoryName, PullRequestNumber, PullRequestSelection, PullRequestsSnapshot, Reference,
};

use super::facets::{PullFacets, Rules};
use super::said::RateLimit;

/// An ask for a repository's pull requests, as `selection` says, which also reads those open under them in their
/// stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestsAsk {
    pub repository: GithubRepositoryName,
    pub selection: PullRequestSelection,
    /// Rules the asker already knows, which aren't read again.
    pub known_rules: Vec<(BranchName, Rules)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesRead {
    pub repository: GithubRepositoryName,
    pub branch: BranchName,
    pub rules: Rules,
}

/// `answers` is in the order asked.
#[derive(Debug)]
pub struct PullRequestsRead {
    pub answers: Vec<Result<PullRequestsSnapshot, Unread>>,
    /// Of each pull request the read looked at, or why it couldn't be read, whether or not the rest of its ask could
    /// be.
    pub summaries: Vec<SummaryRead>,
    pub rules: Vec<RulesRead>,
    /// Of each ask that was read whole, all of an ask's from the same moment.
    pub facets: Vec<FacetsRead>,
    pub rate_limit: Option<RateLimit>,
    pub refused: bool,
}

/// `about` is the pull request GitHub didn't answer for, and `affected` it and those above it in its stack. `None` and
/// empty when it's about the whole ask, such as its repository.
#[derive(Clone, Debug, PartialEq)]
pub struct Unread {
    pub error: ApiError,
    pub about: Option<PullRequestNumber>,
    pub affected: Vec<PullRequestNumber>,
}

impl Unread {
    pub fn whole(error: ApiError) -> Self {
        Self { error, about: None, affected: Vec::new() }
    }
}

#[derive(Debug)]
pub struct SummaryRead {
    pub repository: GithubRepositoryName,
    pub number: PullRequestNumber,
    pub summary: Result<Reference, ApiError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FacetsRead {
    pub repository: GithubRepositoryName,
    pub number: PullRequestNumber,
    pub facets: PullFacets,
    /// When the read began, by the wall clock, since none of what it found is older.
    pub read_at_ms: i64,
}
