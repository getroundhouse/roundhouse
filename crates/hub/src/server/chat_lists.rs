use std::sync::Arc;
use std::time::Instant;

use protocol::client::chat_lists::{Expiration, ListedPullRequest, WorkspaceChange, WorkspaceIndex, WorkspaceRow};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{ChatId, WorkspaceId};
use rrpc::{Change, Context, Error, Feed};
use tokio::sync::{broadcast, watch};

use super::rpc::Service;
use crate::hub::{ChatCache, ChatKey, Followed, Following, Hub, WorkspaceLines, WorkspacePullRequest};
use crate::store::WorkspaceIndexReader;

pub(super) fn expiration(hub: &Hub, workspace: &WorkspaceId, id: &ChatId) -> Option<Expiration> {
    let chat = ChatKey { workspace_id: workspace.clone(), chat_id: id.clone() };
    let cache = hub.observation_value::<ChatCache>(&chat)?;
    let held = cache.held.filter(|_| cache.worth_telling)?;
    let at_ms = held.expires_at_ms()?;
    (at_ms > hub.now_ms()).then_some(Expiration { at_ms, ttl: held.ttl })
}

fn observations(hub: &Hub, row: &mut WorkspaceRow) {
    row.lines = hub.observation::<WorkspaceLines>(&row.id);
    row.pull_request = hub
        .observation_value::<WorkspacePullRequest>(&row.id)
        .and_then(|said| said.pull_request)
        .map(|own| ListedPullRequest { number: own.pull_request.number, phase: own.pull_request.summary.phase() });
}

impl Service {
    pub(super) async fn workspace_list(&self, cx: Context) -> rrpc::Result<Feed<WorkspaceIndex, WorkspaceChange>> {
        let hub = self.hub.clone();
        let (index, waiting, rows, updates) = self
            .scan_until(cx.open_deadline(), |scan| {
                self.hub.read_store(move |store| {
                    let index = store.watch_index();
                    let waiting = index.waiting();
                    let (rows, updates) =
                        index.snapshot(store, &scan, |w, c| expiration(&hub, w, c), |row| observations(&hub, row))?;
                    Ok((index, waiting, rows, updates))
                })
            })
            .await?;
        let feed = Feed::new(rows, 0);
        if !cx.watching() {
            return Ok(feed);
        }
        let following = self.hub.follow([Followed::Directory]);
        Ok(feed.follow(IndexWatch {
            service: self.clone(),
            _following: following,
            index,
            waiting,
            updates,
            through: 0,
        }))
    }
}

struct IndexWatch {
    service: Service,
    _following: Following,
    index: Arc<WorkspaceIndexReader>,
    waiting: watch::Receiver<()>,
    updates: broadcast::Receiver<WorkspaceChange>,
    through: u64,
}

impl rrpc::FeedSource<WorkspaceChange> for IndexWatch {
    async fn next(&mut self) -> rrpc::Result<Change<WorkspaceChange>> {
        let mut revoked = self.service.access.revoked().clone();
        loop {
            tokio::select! {
                biased;
                _ = revoked.wait_for(|value| *value) => return Err(Error::Unauthorized),
                result = self.updates.recv() => {
                    self.service.access.registered()?;
                    let value = result.map_err(|_| Error::Lagged)?;
                    self.through += 1;
                    return Ok(Change::Value { value, through: self.through });
                }
                changed = self.waiting.changed() => changed.map_err(|_| Error::Disconnected)?,
            }
            let index = self.index.clone();
            let hub = self.service.hub.clone();
            self.service
                .scan_until(Instant::now() + INITIAL_READ, |scan| {
                    self.service.hub.read_store(move |store| {
                        index.refresh_changed(
                            store,
                            &scan,
                            |w, c| expiration(&hub, w, c),
                            |row| observations(&hub, row),
                        )
                    })
                })
                .await?;
        }
    }
}
