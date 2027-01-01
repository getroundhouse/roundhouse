use std::collections::{HashMap, HashSet};

use protocol::model::{
    GithubAccountId, OwnPullRequestDetail, OwnPullRequestSaid, OwnSummary, PullRequestDetail, PullRequestFound,
    Workspace, WorkspaceId,
};

use super::reads::{Heard, ReadEnded, ReadWent};
use crate::github_cache::{Item, Told};
use crate::github_logins::DefaultCredential;
use crate::hub::Hub;
use crate::hub::observations::{
    Keeper, Kind, WorkspacePullRequest, WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
use crate::hub::pull_requests::read_in_turn;

#[derive(Default)]
pub(super) struct Workspaces {
    followed: HashSet<WorkspaceId>,
    /// Those followed whose last read since was made and answered. Only what reads them says so, as its end.
    read: HashSet<WorkspaceId>,
    linked: HashMap<WorkspaceId, Item>,
}

impl Hub {
    async fn work_out_workspace(&self, workspace: &Workspace, current: bool) -> Option<Item> {
        let id = &workspace.id;
        self.keep_current_or_not::<WorkspacePullRequest>(id, current).await;
        self.keep_current_or_not::<WorkspacePullRequestDetail>(id, current).await;
        self.keep_current_or_not::<WorkspaceRepositoryUnseen>(id, current).await;
        if let Some(found) = self.known_of(workspace) {
            let ((said, said_at), (detail, detail_at)) = split(found, self.now_ms());
            self.observation_worked_out::<WorkspacePullRequest>(id.clone(), said, said_at).await;
            self.observation_worked_out::<WorkspacePullRequestDetail>(id.clone(), detail, detail_at).await;
        } else {
            // Not looked for yet, or of a pull request the cache has forgotten, or that the record no longer links to.
            self.observation_gone::<WorkspacePullRequest>(id.clone()).await;
            self.observation_gone::<WorkspacePullRequestDetail>(id.clone()).await;
        }
        linked(workspace)
    }

    /// A failed read or a disconnect leaves the last warning in place. A different account has its own access.
    async fn another_account(&self, id: &WorkspaceId, checked: &GithubAccountId) -> bool {
        let Ok(workspace) = self.workspace(id).await else { return false };
        match self.project_credential(&workspace.project_id) {
            DefaultCredential::Account { account, .. }
            | DefaultCredential::Unnamed { account, .. }
            | DefaultCredential::Blocked { account: Some(account), .. } => account != *checked,
            DefaultCredential::NoAccount { .. } | DefaultCredential::Blocked { account: None, .. } => false,
        }
    }

    pub(super) async fn forget_other_accounts_warnings(&self) {
        for id in self.observations.kept_of::<WorkspaceRepositoryUnseen>() {
            if let Some(checked) = self.unseen_of(&id).and_then(|warning| warning.account)
                && self.another_account(&id, &checked).await
            {
                self.observation_gone::<WorkspaceRepositoryUnseen>(id).await;
            }
        }
    }

    /// One it always showed, as most are, is kept of no workspace, which a client reads as showing it. A read that
    /// heard nothing of it leaves what's kept, so a hub that starts again keeps it through such a read.
    async fn keep_unseen(&self, id: &WorkspaceId, heard: Heard, read_at_ms: i64) {
        let unseen = match heard {
            Heard::Unseen(unseen) => {
                // The project may have switched while the finished read waited on the queue.
                if let Some(checked) = &unseen.account
                    && self.another_account(id, checked).await
                {
                    return;
                }
                Some(unseen)
            }
            Heard::Seen if self.observations.keeps::<WorkspaceRepositoryUnseen>(id) => None,
            Heard::Seen | Heard::Nothing => return,
        };
        self.observation_read::<WorkspaceRepositoryUnseen>(id.clone(), unseen, read_at_ms).await;
    }

    async fn keep_current_or_not<K: Kind<Of = WorkspaceId>>(&self, id: &WorkspaceId, current: bool) {
        if current {
            self.observation_kept_by::<K>(id.clone(), Keeper::Hub).await;
        } else {
            self.observation_no_longer_kept_by::<K>(id.clone(), Keeper::Hub, self.now_ms()).await;
        }
    }
}

impl Workspaces {
    fn current(&self, id: &WorkspaceId) -> bool {
        self.read.contains(id)
    }

    /// One the hub doesn't read in turn is current again only from a read after it's read in turn again.
    async fn again(&mut self, hub: &Hub, id: &WorkspaceId) {
        let Ok(workspace) = hub.workspace(id).await else {
            self.linked.remove(id);
            return;
        };
        if !read_in_turn(workspace.status) {
            self.read.remove(id);
        }
        match hub.work_out_workspace(&workspace, self.current(id)).await {
            Some(item) => self.linked.insert(id.clone(), item),
            None => self.linked.remove(id),
        };
    }

    async fn as_of_last_read(&mut self, hub: &Hub, id: &WorkspaceId) {
        if self.read.remove(id) {
            hub.keep_current_or_not::<WorkspacePullRequest>(id, false).await;
            hub.keep_current_or_not::<WorkspacePullRequestDetail>(id, false).await;
            hub.keep_current_or_not::<WorkspaceRepositoryUnseen>(id, false).await;
        }
    }

    pub(super) async fn follow_now(&mut self, hub: &Hub) {
        let now = hub.followers.workspaces();
        let newly: Vec<_> = now.difference(&self.followed).cloned().collect();
        let no_longer: Vec<_> = self.followed.difference(&now).cloned().collect();
        self.followed = now;
        for id in newly {
            self.again(hub, &id).await;
        }
        for id in no_longer {
            self.as_of_last_read(hub, &id).await;
        }
    }

    pub(super) async fn told(&mut self, hub: &Hub, told: &Told) {
        let of = |item: &Item| {
            told.kept.contains(item)
                || told.forgotten.contains(item)
                || told.brief_changed.contains(item)
                || told.stack_changed.contains(item)
        };
        let told: Vec<_> = self.linked.iter().filter(|(_, item)| of(item)).map(|(id, _)| id.clone()).collect();
        for id in told {
            self.again(hub, &id).await;
        }
    }

    pub(super) async fn recorded(&mut self, hub: &Hub, id: &WorkspaceId) {
        self.again(hub, id).await;
    }

    pub(super) fn removed(&mut self, id: &WorkspaceId) {
        self.linked.remove(id);
        self.read.remove(id);
    }

    pub(super) async fn read_ended(&mut self, hub: &Hub, ReadEnded { workspace: id, went, heard, at_ms }: ReadEnded) {
        match went {
            ReadWent::Read if self.followed.contains(&id) => {
                self.read.insert(id.clone());
            }
            ReadWent::Read | ReadWent::Failed => {
                self.read.remove(&id);
            }
            ReadWent::HeldBack => return self.as_of_last_read(hub, &id).await,
            ReadWent::Recounted => {}
        }
        self.again(hub, &id).await;
        hub.keep_unseen(&id, heard, at_ms).await;
    }

    pub(super) async fn all_again(&mut self, hub: &Hub) {
        let Ok(workspaces) = hub.workspace_list(true).await else { return };
        self.linked.retain(|id, _| workspaces.iter().any(|workspace| workspace.id == *id));
        for workspace in workspaces {
            self.again(hub, &workspace.id).await;
        }
    }
}

fn linked(workspace: &Workspace) -> Option<Item> {
    workspace.pull_request_linked().map(|link| Item::new(&link.repository, link.number))
}

/// Each with when what it's worked out from was read, which for a branch with none is now, since what's kept says
/// none, and not when.
fn split(found: PullRequestFound, now_ms: i64) -> ((OwnPullRequestSaid, i64), (OwnPullRequestDetail, i64)) {
    let Some(own) = found.pull_request else {
        return (
            (OwnPullRequestSaid { pull_request: None }, now_ms),
            (OwnPullRequestDetail { pull_request: None }, now_ms),
        );
    };
    let pull_request = &own.pull_request;
    let summary_read_at = pull_request.summary.read_at_ms;
    let facets_read_at = [
        pull_request.history.as_ref().map(|read| read.read_at_ms),
        pull_request.stack.as_ref().map(|read| read.read_at_ms),
        pull_request.checks.as_ref().map(|read| read.read_at_ms),
    ];
    let detail_read_at = facets_read_at.into_iter().flatten().min().unwrap_or(summary_read_at);
    (
        (OwnPullRequestSaid { pull_request: Some(OwnSummary::of(&own)) }, summary_read_at),
        (OwnPullRequestDetail { pull_request: Some(PullRequestDetail::of(pull_request)) }, detail_read_at),
    )
}
