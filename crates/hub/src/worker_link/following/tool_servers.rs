use protocol::client::{ApiError, ErrorCode};
use protocol::model::ProjectId;
use protocol::worker::ToolServersSet;
use tokio::sync::watch;
use tracing::info;

use super::super::WorkerLink;
use super::Followed;
use crate::tool_servers::{SentToolServers, ServersAsSent};

pub(in super::super) struct Servers {
    /// With its workspace's project, whose servers are all its worker is sent. `None` for a worker that's sent none:
    /// one that builds a base image, or one that has said it passes on none, as one from before they did says.
    sent: Option<(watch::Receiver<SentToolServers>, ProjectId)>,
    last: ServersAsSent,
}

impl Servers {
    pub(in super::super) fn new(sent: watch::Receiver<SentToolServers>, project: ProjectId) -> Self {
        Self { sent: Some((sent, project)), last: ServersAsSent::default() }
    }

    pub(in super::super) fn none() -> Self {
        Self { sent: None, last: ServersAsSent::default() }
    }
}

impl Followed for Servers {
    type Set = ToolServersSet;

    const CALLED: &'static str = "tool servers";

    fn set(&mut self) -> ToolServersSet {
        let Some((sent, project)) = &mut self.sent else { return ToolServersSet { servers: Vec::new() } };
        let (theirs, as_sent) = sent.borrow_and_update().to(project);
        self.last = as_sent;
        theirs
    }

    fn applied(&mut self, link: &WorkerLink) {
        link.has_tool_servers(&self.last);
    }

    async fn changed(&mut self) -> bool {
        match &mut self.sent {
            Some((sent, _)) => sent.changed().await.is_ok(),
            None => false,
        }
    }

    /// One that doesn't know the request goes without, and so do its agents, and the hub sends it no more keys. A
    /// worker that passes calls on has nothing to refuse a set for, so any other refusal has failed it.
    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        if refused.code != ErrorCode::Unsupported {
            return Err(refused);
        }
        self.sent = None;
        info!(
            name: "worker.tool_servers_unsupported",
            link = %link,
            "A worker is too old to pass calls on to the hub's tool servers, so its agents have none of them"
        );
        Ok(())
    }
}
