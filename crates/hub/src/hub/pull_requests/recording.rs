use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    BranchName, GithubRepositoryName, IssueNumber, OwnPullRequest, PullRequestFound, PullRequestLink,
    PullRequestLinked, ReviewCommits, Workspace,
};
use protocol::worker::ReviewBase;

use super::super::Hub;
use super::reading::Counted;
use super::unseen::OwnUnread;

impl Hub {
    /// GitHub showing no repository says nothing of whether there's one, so a pull request found before is kept, and
    /// none found before is no longer known, so no app offers to create one there. Returns the workspace too if this
    /// changed it.
    pub(super) async fn record(
        self: &Arc<Self>,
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
        let Some(linked) = found.linked(workspace) else { return Ok((None, None)) };
        if let Some(own) = &found.read.pull_request {
            let counted = Counted { url: own.pull_request.said().about.url.clone(), files: own.local.uncommitted };
            self.pull_requests.counted.lock().insert(workspace.id.clone(), counted);
        }
        let (id, on) = (workspace.id.clone(), found.on);
        let changed =
            self.blocking(move |store| store.set_workspace_pull_request(&id, Some(&linked), on.as_ref())).await?;
        if changed.as_ref().is_some_and(|next| ReviewBase::of(next) != ReviewBase::of(workspace)) {
            self.watches_changed(&workspace.id);
            self.refresh_lines(&workspace.id);
        }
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
    fn linked(&self, workspace: &Workspace) -> Option<PullRequestLinked> {
        let Some(own) = &self.read.pull_request else { return Some(PullRequestLinked { link: None }) };
        let link = PullRequestLink {
            repository: self.into.clone()?,
            number: IssueNumber::try_from(own.pull_request.number.get()).ok()?,
            url: own.pull_request.said().about.url.clone(),
            review: self.on.as_ref().and_then(|on| review(workspace, on, own)),
        };
        Some(PullRequestLinked { link: Some(link) })
    }
}

/// Keep the destination we first saw for this revision. Fetching a merged PR can move the workspace's base ref
/// before the next GitHub read, including when only the bottom of a stack has merged.
fn review(workspace: &Workspace, on: &BranchName, own: &OwnPullRequest) -> Option<ReviewCommits> {
    let pr = &own.pull_request;
    let summary = pr.said();
    if workspace.pull_request_branch.as_ref() == Some(on)
        && let Some(known) = workspace.pull_request_linked()
        && known.url == summary.about.url
        && let Some(previous) = &known.review
        // GitHub can rebase the rest of a stack on merge before this checkout moves.
        && (previous.head == summary.head || own.local.behind > 0)
    {
        return Some(previous.clone());
    }

    let base = workspace.base_ref.as_deref()?;
    let branch = base
        .strip_prefix("refs/remotes/origin/")
        .or_else(|| base.strip_prefix("origin/"))
        .or_else(|| base.strip_prefix("refs/heads/"))
        .unwrap_or(base);
    let mut start = (summary.base_branch.as_str() == branch).then_some(&summary.base);
    if let Some(stack) = pr.stack_said()
        && stack.destination.as_str() == branch
        && let Some(members) = &stack.members
        && let Some(at) = members.iter().position(|m| m.number == pr.number)
    {
        // Stack order survives a restack. Only follow the links still present in this revision, or we could
        // count unrelated commits added to the destination before GitHub rebased the upper PR.
        for lower in members[..at].iter().rev() {
            if &lower.head != start.unwrap_or(&summary.base) {
                break;
            }
            start = Some(&lower.base);
        }
    }
    Some(ReviewCommits { base: start?.clone(), head: summary.head.clone() })
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::{pull_request, workspace};
    use protocol::model::{Local, OwnPullRequest, PrState, StackMember};

    use super::{Found, ReviewBase, ReviewCommits, review};
    use crate::hub::tests::hub_with_worktree;

    #[tokio::test]
    async fn recording_a_merge_keeps_the_start_until_a_new_revision_or_another_branch() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let id = "w".into();
        let on = protocol::model::BranchName::from("feature");
        let mut pr = pull_request(7);
        let found = |pr: &protocol::model::PullRequest| {
            Ok(Found::of(
                OwnPullRequest { pull_request: pr.clone(), local: Local::default() },
                pr.repository.clone(),
                Some(on.clone()),
            ))
        };
        let original = hub.workspace(&id).await.unwrap();
        hub.record(&original, &found(&pr)).await.unwrap();
        let open = hub.ready_workspace(&id).await.unwrap();
        let commits = ReviewCommits { base: "base".into(), head: "head-7".into() };
        assert_eq!(open.changes().review, Some(ReviewBase { branch: on.clone(), commits }));

        pr.summary.said.base = "after-merge".into();
        pr.summary.said.state = PrState::Merged;
        pr.stack = None;
        let (_, changed) = hub.record(open.workspace(), &found(&pr)).await.unwrap();
        assert!(changed.is_none());
        assert_eq!(hub.ready_workspace(&id).await.unwrap().changes(), open.changes());

        pr.summary.said.head = "new".into();
        let mut own = OwnPullRequest { pull_request: pr.clone(), local: Local { behind: 1, ..Local::default() } };
        assert_eq!(review(open.workspace(), &on, &own), open.changes().review.map(|review| review.commits));
        own.local.behind = 0;
        let next = review(open.workspace(), &on, &own).unwrap();
        assert_eq!(next.base, pr.said().base);
        assert_eq!(next.head, pr.said().head);
        hub.record(open.workspace(), &Ok(Found::nothing(Some("next".into())))).await.unwrap();
        assert!(hub.ready_workspace(&id).await.unwrap().changes().review.is_none());
    }

    #[test]
    fn a_first_read_after_a_merge_uses_the_bottom_only_for_a_workspace_based_on_the_destination() {
        let mut workspace = workspace("feature");
        let mut pr = pull_request(7);
        pr.summary.said.state = PrState::Merged;
        pr.summary.said.base_branch = "lower".into();
        pr.summary.said.base = "head-6".into();
        let member = |number: u64, base: &str| StackMember {
            number: number.try_into().unwrap(),
            title: String::new(),
            url: String::new(),
            head: format!("head-{number}").as_str().into(),
            base: base.into(),
            rollup: None,
            state: Some(PrState::Merged),
        };
        pr.stack.as_mut().unwrap().said.members = Some(vec![member(6, "bottom"), member(7, "head-6")]);
        let mut own = OwnPullRequest { pull_request: pr, local: Local::default() };
        let mut start = |base: &str| {
            workspace.base_ref = Some(base.to_owned());
            review(&workspace, &workspace.branch, &own).map(|review| review.base)
        };
        assert_eq!(start("origin/main"), Some("bottom".into()));
        assert_eq!(start("refs/remotes/origin/main"), Some("bottom".into()));
        assert_eq!(start("refs/heads/lower"), Some("head-6".into()));
        assert_eq!(start("another"), None);
        assert_eq!(start("refs/tags/main"), None);

        // GitHub has squashed the lower PR and rebased the upper one on a newer main. The original stack
        // still appears in full, but the checkout now starts above other work that landed in the meantime.
        workspace.base_ref = Some("origin/main".into());
        let pr = &mut own.pull_request;
        pr.summary.said.base_branch = "main".into();
        pr.summary.said.base = "new-main".into();
        pr.stack.as_mut().unwrap().said.members = Some(vec![member(6, "bottom"), member(7, "new-main")]);
        assert_eq!(review(&workspace, &workspace.branch, &own).unwrap().base.as_str(), "new-main");
    }
}
