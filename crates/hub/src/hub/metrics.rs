use std::collections::HashMap;

use protocol::model::{RunId, SessionId, WorkspaceId};

use super::Hub;
use crate::worker_link::WorkerLinkId;

impl Hub {
    /// The worker only reports run numbers. Resolve them from this link's open
    /// chats without holding the session map while taking each chat's lock.
    pub(crate) fn runs_on_worker(&self, workspace: &WorkspaceId, link: WorkerLinkId) -> HashMap<RunId, SessionId> {
        let sessions: Vec<_> =
            self.sessions.lock().live.values().filter(|s| &s.workspace_id == workspace).cloned().collect();
        sessions.into_iter().filter_map(|s| Some((s.run_on(link)?, s.id.clone()))).collect()
    }
}
