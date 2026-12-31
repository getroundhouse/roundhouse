use protocol::client::HubNotice;
use protocol::client::workspaces::{DetailChange, WorkspaceDetail, WorkspaceTerminals};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{ObservationKey, RecordKey, WorkspaceId};
use rrpc::{Change, Context, Error, Feed};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

use super::chats::gone;
use super::rpc::Service;
use crate::hub::{
    Followed, Following, Hub, Notices, WorkspaceBranches, WorkspaceChanges, WorkspacePullRequest,
    WorkspacePullRequestDetail, WorkspaceRepositoryUnseen, WorkspaceWorkerBuild,
};
use crate::store::View;

impl Service {
    pub(super) async fn workspace_detail(
        &self,
        cx: Context,
        id: WorkspaceId,
    ) -> rrpc::Result<Feed<WorkspaceDetail, DetailChange>> {
        // Register before reading either the database or the worker's current observations.
        let notices = self.hub.subscribe_feed();
        let (initial, setup) = self.scan_until(cx.open_deadline(), |_| detail(&self.hub, &id, cx.watching())).await?;
        let Some(setup) = setup else {
            return Ok(Feed::new(initial, 0));
        };
        let following = self.hub.follow([Followed::Workspace(id)]);
        Ok(Feed::new(initial.clone(), 0).follow(Watch {
            service: self.clone(),
            _following: following,
            notices,
            setup,
            sent: initial,
            through: 0,
        }))
    }
}

async fn detail(
    hub: &Hub,
    id: &WorkspaceId,
    watching: bool,
) -> rrpc::Result<(WorkspaceDetail, Option<watch::Receiver<()>>)> {
    let key = id.clone();
    let (workspace, setup) = hub
        .blocking(move |store| {
            let setup = watching.then(|| store.watch(View::Setup(key.clone())));
            Ok((store.workspace_detail(&key)?, setup))
        })
        .await
        .map_err(|e| gone(&e))?;
    let comments = hub.comment_list(id.clone()).await.map_err(|e| gone(&e))?;
    let detail = WorkspaceDetail {
        changes: hub.observation::<WorkspaceChanges>(id),
        branches: hub.observation::<WorkspaceBranches>(id),
        summary: hub.observation::<WorkspacePullRequest>(id),
        pull_request: hub.observation::<WorkspacePullRequestDetail>(id),
        unseen: hub.observation::<WorkspaceRepositoryUnseen>(id),
        build: hub.observation::<WorkspaceWorkerBuild>(id),
        can_compare: Some(true),
        comments,
        ..workspace
    };
    Ok((detail, setup))
}

struct Watch {
    service: Service,
    _following: Following,
    notices: Notices,
    setup: watch::Receiver<()>,
    sent: WorkspaceDetail,
    through: u64,
}

impl rrpc::FeedSource<DetailChange> for Watch {
    async fn next(&mut self) -> rrpc::Result<Change<DetailChange>> {
        loop {
            let change = tokio::select! {
                notice = next_notice(&self.service, &mut self.notices, &self.sent.id) => self.refresh(notice?.as_ref()).await?,
                changed = self.setup.changed() => {
                    changed.map_err(|_| Error::Disconnected)?;
                    let id = self.sent.id.clone();
                    let next = self.service.scan_until(std::time::Instant::now() + INITIAL_READ, |_| {
                        self.service.hub.read_store(move |store| store.running_setup(&id))
                    }).await?;
                    replace(&mut self.sent.running_setup, next).map(DetailChange::Setup)
                }
            };
            if let Some(value) = change {
                self.service.access.registered()?;
                self.through += 1;
                return Ok(Change::Value { value, through: self.through });
            }
        }
    }
}

impl Watch {
    // A notice may predate the initial read or arrive after another writer's. Reread just the affected part.
    #[expect(clippy::wildcard_enum_match_arm, reason = "Only records in the pane can change this read")]
    async fn refresh(&mut self, notice: &HubNotice) -> rrpc::Result<Option<DetailChange>> {
        let id = &self.sent.id;
        let hub = &self.service.hub;
        let until = std::time::Instant::now() + INITIAL_READ;
        let change = match notice {
            HubNotice::Workspace(w) if w.id == *id && w.rev > self.sent.rev => {
                self.sent.rev = w.rev;
                Some(DetailChange::Saved {
                    path: w.path.clone(),
                    base_ref: w.base_ref.clone(),
                    port_base: w.port_base,
                    comment_draft: w.comment_draft.clone(),
                    rev: w.rev,
                })
            }
            HubNotice::Observation(value) => self.observation(&value.key()),
            HubNotice::ObservationRemoved { observation, .. } => self.observation(observation),
            _ if comments_changed(&self.sent, notice) => {
                let next = self
                    .service
                    .scan_until(until, |_| async { hub.comment_list(id.clone()).await.map_err(|e| gone(&e)) })
                    .await?;
                replace(&mut self.sent.comments, next).map(DetailChange::Comments)
            }
            _ => None,
        };
        Ok(change)
    }

    #[expect(clippy::wildcard_enum_match_arm, reason = "Only these observations belong to the pane")]
    fn observation(&mut self, key: &ObservationKey) -> Option<DetailChange> {
        let hub = &self.service.hub;
        let id = &self.sent.id;
        match key {
            ObservationKey::WorkspaceChanges { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.changes, hub.observation::<WorkspaceChanges>(id)).map(DetailChange::Changes)
            }
            ObservationKey::WorkspaceBranches { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.branches, hub.observation::<WorkspaceBranches>(id)).map(DetailChange::Branches)
            }
            ObservationKey::WorkspacePullRequest { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.summary, hub.observation::<WorkspacePullRequest>(id))
                    .map(|v| DetailChange::Summary(Box::new(v)))
            }
            ObservationKey::WorkspacePullRequestDetail { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.pull_request, hub.observation::<WorkspacePullRequestDetail>(id))
                    .map(|v| DetailChange::PullRequest(Box::new(v)))
            }
            ObservationKey::WorkspaceRepositoryUnseen { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.unseen, hub.observation::<WorkspaceRepositoryUnseen>(id))
                    .map(DetailChange::Unseen)
            }
            ObservationKey::WorkspaceWorkerBuild { workspace_id } if workspace_id == id => {
                replace(&mut self.sent.build, hub.observation::<WorkspaceWorkerBuild>(id)).map(DetailChange::Build)
            }
            _ => None,
        }
    }
}

fn replace<T: PartialEq + Clone>(before: &mut T, next: T) -> Option<T> {
    if *before == next {
        return None;
    }
    before.clone_from(&next);
    Some(next)
}

fn comments_changed(sent: &WorkspaceDetail, notice: &HubNotice) -> bool {
    matches!(notice, HubNotice::Comment(c) if c.workspace_id == sent.id)
        || matches!(notice, HubNotice::Removed { record: RecordKey::Comment { id }, .. } if sent.comments.iter().any(|c| c.id == *id))
}

fn terminals_changed(sent: &WorkspaceTerminals, notice: &HubNotice) -> bool {
    matches!(notice, HubNotice::Terminal(t) if t.workspace_id == sent.id)
        || matches!(notice, HubNotice::Removed { record: RecordKey::Terminal { id }, .. } if sent.terminals.iter().any(|t| t.id == *id))
}

impl Service {
    pub(super) async fn workspace_terminals(
        &self,
        cx: Context,
        id: WorkspaceId,
    ) -> rrpc::Result<Feed<WorkspaceTerminals, WorkspaceTerminals>> {
        let notices = self.hub.subscribe_feed();
        self.scan_until(cx.open_deadline(), |_| async { self.hub.workspace(&id).await.map_err(|e| gone(&e)) }).await?;
        let sent = WorkspaceTerminals { terminals: self.hub.workspace_terminals(&id), id };
        if !cx.watching() {
            return Ok(Feed::new(sent, 0));
        }
        Ok(Feed::new(sent.clone(), 0).follow(Terminals { service: self.clone(), notices, sent, through: 0 }))
    }
}

struct Terminals {
    service: Service,
    notices: Notices,
    sent: WorkspaceTerminals,
    through: u64,
}

impl rrpc::FeedSource<WorkspaceTerminals> for Terminals {
    async fn next(&mut self) -> rrpc::Result<Change<WorkspaceTerminals>> {
        loop {
            let notice = next_notice(&self.service, &mut self.notices, &self.sent.id).await?;
            if terminals_changed(&self.sent, &notice) {
                self.service.access.registered()?;
                let now = self.service.hub.workspace_terminals(&self.sent.id);
                if self.sent.terminals != now {
                    self.sent.terminals = now;
                    self.through += 1;
                    return Ok(Change::Value { value: self.sent.clone(), through: self.through });
                }
            }
        }
    }
}

async fn next_notice(
    service: &Service,
    notices: &mut Notices,
    id: &WorkspaceId,
) -> rrpc::Result<std::sync::Arc<HubNotice>> {
    let mut revoked = service.access.revoked().clone();
    let notice = tokio::select! {
        biased;
        _ = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
        result = notices.recv() => result.map_err(|e| match e {
            RecvError::Closed => Error::Disconnected,
            RecvError::Lagged(_) => Error::Lagged,
        })?,
    };
    if matches!(notice.as_ref(), HubNotice::Resync) {
        return Err(Error::Lagged);
    }
    if matches!(notice.as_ref(), HubNotice::Removed {record: RecordKey::Workspace {id: gone}, ..} if gone == id) {
        return Err(Error::Expired);
    }
    Ok(notice)
}
