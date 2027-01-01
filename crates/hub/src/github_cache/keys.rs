use protocol::model::{BranchName, GithubRepositoryName, GithubStackId, IssueNumber, PullRequestNumber};
use serde::{Deserialize, Serialize};

/// An issue or pull request, by its repository in lower case, since GitHub's names ignore case, and its number, which
/// issues and pull requests share.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Item {
    repository: String,
    number: IssueNumber,
}

impl Item {
    pub(crate) fn new(repository: &GithubRepositoryName, number: IssueNumber) -> Self {
        Self { repository: repository.as_str().to_ascii_lowercase(), number }
    }

    pub(super) fn numbered(&self, number: PullRequestNumber) -> bool {
        self.number.get() == number.get()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct StackOf {
    repository: String,
    pub(super) id: GithubStackId,
}

impl StackOf {
    pub(super) fn new(item: &Item, id: GithubStackId) -> Self {
        Self { repository: item.repository.clone(), id }
    }

    pub(super) fn member(&self, number: PullRequestNumber) -> Option<Item> {
        Some(Item { repository: self.repository.clone(), number: IssueNumber::try_from(number.get()).ok()? })
    }

    pub(super) fn in_repository_of(&self, item: &Item) -> bool {
        self.repository == item.repository
    }
}

/// A branch, by its repository, in lower case, and its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BranchOf {
    repository: String,
    branch: BranchName,
}

impl BranchOf {
    pub(crate) fn new(repository: &GithubRepositoryName, branch: BranchName) -> Self {
        Self { repository: repository.as_str().to_ascii_lowercase(), branch }
    }

    pub(super) fn repository(&self) -> &str {
        &self.repository
    }

    pub(super) fn branch(&self) -> &BranchName {
        &self.branch
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Subject {
    Item(Item),
    Branch(BranchOf),
    Stack(StackOf),
}

/// No number starts with it.
const BRANCH: &str = "refs/heads/";
const STACK: &str = "stack/";

impl Subject {
    /// `None` for what this build didn't write.
    pub(super) fn from_kept(repository: String, key: &str) -> Option<Self> {
        if let Some(branch) = key.strip_prefix(BRANCH) {
            return Some(Self::Branch(BranchOf { repository, branch: BranchName::from(branch) }));
        }
        if let Some(id) = key.strip_prefix(STACK) {
            return Some(Self::Stack(StackOf { repository, id: id.into() }));
        }
        let number = IssueNumber::try_from(key.parse::<u64>().ok()?).ok()?;
        Some(Self::Item(Item { repository, number }))
    }

    pub(super) fn repository(&self) -> &str {
        match self {
            Self::Item(item) => &item.repository,
            Self::Branch(branch) => &branch.repository,
            Self::Stack(stack) => &stack.repository,
        }
    }

    pub(super) fn key(&self) -> String {
        match self {
            Self::Item(item) => item.number.to_string(),
            Self::Branch(branch) => format!("{BRANCH}{}", branch.branch.as_str()),
            Self::Stack(stack) => format!("{STACK}{}", stack.id),
        }
    }
}

/// Read only when what asks needs it fresher than it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Facet {
    /// The PR fields returned by both stack and individual queries.
    Brief,
    /// An issue, or the remaining fields of a PR summary.
    Summary,
    /// A branch's rules for the checks a pull request into it needs.
    Rules,
    /// When a review last asked for changes, and a pull request last left the merge queue.
    History,
    /// Where a pull request is in its stack.
    Stack,
    /// A stack’s members in order.
    Membership,
    /// The checks reported for the commit a pull request's checks run on, with that commit.
    Checks,
}

impl Facet {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Brief => "brief",
            Self::Summary => "summary",
            Self::Rules => "rules",
            Self::History => "history",
            Self::Stack => "stack",
            Self::Membership => "membership",
            Self::Checks => "checks",
        }
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        [Self::Brief, Self::Summary, Self::Rules, Self::History, Self::Stack, Self::Membership, Self::Checks]
            .into_iter()
            .find(|facet| facet.name() == name)
    }
}
