//! Following a workspace is also what has the hub read what GitHub says of its pull request closely.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::client::listed::{Listed, WorkspaceObservations};
use protocol::model::{Level, WorkspaceId};
use tokio::sync::{mpsc, oneshot};

use super::notices::{forward, send_listed};
use super::starting::Feeding;
use crate::hub::Hub;
use crate::server::{Closer, Outgoing};

/// The list is queued first, and the `Subscribe` that starts it waits for that before its reply, so a client that has
/// the reply with no list before it knows the hub refused the workspace.
pub(super) async fn feeding(
    hub: &Arc<Hub>,
    id: WorkspaceId,
    subscription_id: u64,
    frames: mpsc::Sender<Outgoing>,
    closer: Closer,
) -> Result<(Feeding, oneshot::Receiver<()>), ApiError> {
    hub.workspace(&id).await?;
    // Before the list, so nothing that changes after it is missed.
    let feed = hub.subscribe_feed();
    let first = listed(hub, &id).await?;
    let (queued, is_queued) = oneshot::channel();
    let hub = hub.clone();
    let feeding: Feeding = Box::pin(async move {
        let connected = send_listed(&frames, subscription_id, Listed::Workspace(first)).await;
        // An error only means nothing waits for it any more.
        let _ = queued.send(());
        if !connected {
            return;
        }
        let list = || async { Ok(Listed::Workspace(listed(&hub, &id).await?)) };
        forward(feed, &Level::Workspace { id: id.clone() }, subscription_id, &frames, &closer, list).await;
    });
    Ok((feeding, is_queued))
}

async fn listed(hub: &Hub, id: &WorkspaceId) -> Result<WorkspaceObservations, ApiError> {
    let (observations, rev) = hub.observations_at(&Level::Workspace { id: id.clone() }).await?;
    Ok(WorkspaceObservations { workspace_id: id.clone(), observations, rev })
}
