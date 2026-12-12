use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    BranchName, GithubRepositoryName, IssueNumber, OwnPullRequest, PullRequestFound, PullRequestLink,
    PullRequestLinked, Workspace,
};

use super::super::Hub;
use super::reading::Counted;
use super::unseen::OwnUnread;

impl Hub {
    /// GitHub showing no repository says nothing of whether there's one, so a pull request found before is kept, and
    /// none found before is no longer known, so no app offers to create one there. Returns the workspace too if this
    /// changed it.
    pub(super) async fn record(
        &self,
        workspace: &Workspace,
        read: &Result<Found, OwnUnread>,
    ) -> Result<(Option<PullRequestFound>, Option<Workspace>), ApiError> {
        let found = match read {
            Ok(found) => found.clone(),
            // What was found before is kept, on the branch it was found on, since nothing new was found.
            // But not where GitHub last showed no repository, where none is no longer known, as below, so a read that
            // fails after one that couldn't see it doesn't say there's none again.
            Err(OwnUnread::Failed(e))
                if matches!(e.code, ErrorCode::Unavailable | ErrorCode::NotFound)
                    && workspace.pull_request_link.is_none()
                    && self.unseen_of(&workspace.id).is_none() =>
            {
                Found::nothing(workspace.pull_request_branch.clone())
            }
            Err(OwnUnread::Unseen { .. }) if workspace.pull_request_link.as_ref().is_some_and(|l| l.link.is_none()) => {
                let id = workspace.id.clone();
                let changed = self.blocking(move |store| store.set_workspace_pull_request(&id, None, None)).await?;
                return Ok((None, changed));
            }
            Err(OwnUnread::Failed(_) | OwnUnread::Unseen { .. } | OwnUnread::NotKnown) => return Ok((None, None)),
        };
        let Some(linked) = found.linked() else { return Ok((None, None)) };
        if let Some(own) = &found.read.pull_request {
            let counted = Counted { url: own.pull_request.said().about.url.clone(), files: own.local.uncommitted };
            self.pull_requests.counted.lock().insert(workspace.id.clone(), counted);
        }
        let (id, on) = (workspace.id.clone(), found.on);
        let changed =
            self.blocking(move |store| store.set_workspace_pull_request(&id, Some(&linked), on.as_ref())).await?;
        Ok((Some(found.read), changed))
    }
}

#[derive(Clone)]
pub(super) struct Found {
    pub(super) read: PullRequestFound,
    /// `None` where no pull request was found.
    into: Option<GithubRepositoryName>,
    pub(super) on: Option<BranchName>,
}

impl Found {
    pub(super) fn of(pull_request: OwnPullRequest, into: GithubRepositoryName, on: Option<BranchName>) -> Self {
        Self { read: PullRequestFound { pull_request: Some(pull_request) }, into: Some(into), on }
    }

    pub(super) fn nothing(on: Option<BranchName>) -> Self {
        Self { read: PullRequestFound { pull_request: None }, into: None, on }
    }

    /// `None` for a number no pull request can have, which GitHub doesn't give.
    fn linked(&self) -> Option<PullRequestLinked> {
        let Some(own) = &self.read.pull_request else { return Some(PullRequestLinked { link: None }) };
        let link = PullRequestLink {
            repository: self.into.clone()?,
            number: IssueNumber::try_from(own.pull_request.number.get()).ok()?,
            url: own.pull_request.said().about.url.clone(),
        };
        Some(PullRequestLinked { link: Some(link) })
    }
}
