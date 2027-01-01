use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{
    BranchName, GithubRepositoryName, PullRequest, PullRequestNumber, PullRequestSelection, PullRequestsSnapshot,
    Reference,
};

use super::facets::{PullFacets, Rules};
use super::said::RateLimit;
use super::stacks::StackMembership;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestsAsk {
    pub repository: GithubRepositoryName,
    pub selection: PullRequestSelection,
    expand: bool,
    /// Rules the asker already knows, which aren't read again.
    pub known_rules: Vec<(BranchName, Rules)>,
}

impl PullRequestsAsk {
    /// Read the selected pull requests in detail and their stacks in full.
    pub fn selected(repository: GithubRepositoryName, selection: impl Into<PullRequestSelection>) -> Self {
        Self { repository, selection: selection.into(), expand: false, known_rules: Vec::new() }
    }

    /// Also read individual checks and history for the open pull requests below each selected open one.
    #[must_use]
    pub fn with_open_dependencies(mut self) -> Self {
        self.expand = true;
        self
    }

    pub(super) fn expands(&self, number: PullRequestNumber) -> bool {
        self.expand && self.selection.numbers().binary_search(&number).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesRead {
    pub repository: GithubRepositoryName,
    pub branch: BranchName,
    pub rules: Rules,
}

/// A single ask's detailed pull requests and the shared stack each belongs to.
#[derive(Debug)]
pub struct Pulls {
    pub snapshot: PullRequestsSnapshot,
    pub(super) stacks: BTreeMap<PullRequestNumber, Arc<StackMembership>>,
}

impl Pulls {
    /// Include the full stack only for a pull request being displayed on its own.
    pub fn with_stack(&self, number: PullRequestNumber) -> Option<PullRequest> {
        let mut pull = self.snapshot.get(number)?.clone();
        if let (Some(stack), Some(membership)) = (&mut pull.stack, self.stacks.get(&number)) {
            stack.said.members = Some(membership.members.clone());
        }
        Some(pull)
    }
}

/// `answers` is in the order asked.
#[derive(Debug)]
pub struct PullRequestsRead {
    pub answers: Vec<Result<Pulls, Unread>>,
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
