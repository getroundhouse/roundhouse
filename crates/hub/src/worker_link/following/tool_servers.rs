use protocol::client::ApiError;
use protocol::model::ProjectId;
use protocol::worker::ToolServersSet;
use tokio::sync::watch;

use super::super::WorkerLink;
use super::Followed;
use crate::tool_servers::{SentToolServers, ServersAsSent};

pub(super) struct Servers {
    sent: watch::Receiver<SentToolServers>,
    /// Its workspace's, whose servers are all its worker is sent.
    project: ProjectId,
    last: ServersAsSent,
}

impl Servers {
    pub(super) fn new(sent: watch::Receiver<SentToolServers>, project: ProjectId) -> Self {
        Self { sent, project, last: ServersAsSent::default() }
    }
}

impl Followed for Servers {
    type Set = ToolServersSet;

    const CALLED: &'static str = "tool servers";

    fn set(&mut self) -> ToolServersSet {
        let (theirs, as_sent) = self.sent.borrow_and_update().to(&self.project);
        self.last = as_sent;
        theirs
    }

    fn applied(&mut self, link: &WorkerLink) {
        link.state().has_tool_servers(&self.last);
    }

    async fn changed(&mut self) -> bool {
        self.sent.changed().await.is_ok()
    }

    fn refused(&mut self, _: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        Err(refused)
    }
}
