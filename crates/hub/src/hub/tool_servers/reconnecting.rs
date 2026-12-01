use std::sync::Arc;

use protocol::model::WorkspaceId;

use super::super::Hub;
use crate::worker_link::WorkerLink;

impl Hub {
    /// A renewal and a rename leave a server as it was, so neither wakes any. From as it's called, rather than as it's
    /// first polled, so none is missed between.
    pub(crate) fn reconnect_as_changed(
        self: Arc<Self>,
        workspace_id: WorkspaceId,
        link: Arc<WorkerLink>,
    ) -> impl Future<Output = ()> + Send + use<> {
        let mut servers = link.tool_servers();
        async move {
            loop {
                tokio::select! {
                    changed = servers.changed() => if changed.is_err() { return },
                    () = link.wait_closed() => return,
                }
                let live: Vec<_> = self.sessions.lock().live.values().cloned().collect();
                for session in live.iter().filter(|session| session.workspace_id == workspace_id) {
                    session.wake_reconnects();
                }
            }
        }
    }
}
