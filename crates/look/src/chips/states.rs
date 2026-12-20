use gpui_kit::assets::IconName;
use gpui_kit::{App, Hsla};

use crate::colors::colors;
use crate::named::named;
use crate::work::Work;

named! {
    /// Where an issue stands on GitHub, in the colour of the pull request's state it's most like.
    IssueState {
        /// Open.
        Open,
        /// Closed as done.
        Done,
        /// Closed as not planned, or as a duplicate.
        NotPlanned,
    }
}

named! {
    /// Where a pull request stands on GitHub, in the colour the sidebar's fan gives it.
    PullRequestState {
        /// Open, ready or not.
        Open,
        /// A draft.
        Draft,
        /// In the merge queue.
        Queued,
        /// Merged.
        Merged,
        /// Closed without merging.
        Closed,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubState {
    Issue(IssueState),
    PullRequest(PullRequestState),
}

impl IssueState {
    pub const fn icon(self) -> IconName {
        match self {
            IssueState::Open => IconName::CircleDot,
            IssueState::Done => IconName::CircleCheck,
            IssueState::NotPlanned => IconName::CircleSlash,
        }
    }

    const fn colored_as(self) -> PullRequestState {
        match self {
            IssueState::Open => PullRequestState::Open,
            IssueState::Done => PullRequestState::Merged,
            IssueState::NotPlanned => PullRequestState::Draft,
        }
    }

    pub fn color(self, cx: &App) -> Hsla {
        self.colored_as().color(cx)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        [format!("{self:?}"), format!("{:?}", self.icon()), format!("{:?}", self.colored_as())]
    }
}

impl PullRequestState {
    pub const fn icon(self) -> IconName {
        match self {
            PullRequestState::Open | PullRequestState::Queued => IconName::GitPullRequest,
            PullRequestState::Draft => IconName::GitPullRequestDraft,
            PullRequestState::Merged => IconName::GitMerge,
            PullRequestState::Closed => IconName::GitPullRequestClosed,
        }
    }

    const fn work(self) -> Work {
        match self {
            PullRequestState::Open => Work::Open,
            PullRequestState::Draft => Work::Draft,
            PullRequestState::Queued => Work::Queued,
            PullRequestState::Merged => Work::Merged,
            PullRequestState::Closed => Work::Closed,
        }
    }

    pub fn color(self, cx: &App) -> Hsla {
        self.work().fan(colors(cx))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        [format!("{self:?}"), format!("{:?}", self.icon()), format!("{:?}", self.work())]
    }
}

impl GithubState {
    pub const fn icon(self) -> IconName {
        match self {
            GithubState::Issue(state) => state.icon(),
            GithubState::PullRequest(state) => state.icon(),
        }
    }

    pub fn color(self, cx: &App) -> Hsla {
        match self {
            GithubState::Issue(state) => state.color(cx),
            GithubState::PullRequest(state) => state.color(cx),
        }
    }
}

impl From<IssueState> for GithubState {
    fn from(state: IssueState) -> Self {
        GithubState::Issue(state)
    }
}

impl From<PullRequestState> for GithubState {
    fn from(state: PullRequestState) -> Self {
        GithubState::PullRequest(state)
    }
}
