//! Whether a chat may use apps, which its worker asks before each of the `computer` server's calls. Whether it can is
//! found on the machine the worker runs on, as the chat's helper starts there.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{RunId, SessionId};
use protocol::worker::ComputerAllowed;
use protocol::worker::computer::Permission;

use super::super::Hub;
use crate::store::WorkerScope;
use crate::worker_link::WorkerLinkId;

impl Hub {
    pub(in crate::hub) fn computer_permission(
        &self,
        scope: WorkerScope,
        link: WorkerLinkId,
        chat: &SessionId,
        run: RunId,
    ) -> Permission {
        let workspace = match scope {
            WorkerScope::Workspace(workspace) => workspace,
            WorkerScope::WithoutWorkspace => return Permission::Unsupported,
            WorkerScope::ChatUnavailable => return Permission::ChatUnavailable,
        };
        let sessions = self.sessions.lock();
        let Some(session) = sessions.live.get(chat) else { return Permission::ChatUnavailable };
        if session.workspace_id != workspace || !session.runs_on(link, run) {
            return Permission::ChatUnavailable;
        }
        if self.computer_on() { Permission::Allowed } else { Permission::Disabled }
    }

    /// Only while computer use is on, wherever the chat's workspace is.
    pub(super) fn computer_allowed(&self) -> Result<ComputerAllowed, ApiError> {
        if !self.computer_on() {
            return Err(ApiError::new(ErrorCode::Unavailable, "Computer use is off, so agents can't use apps"));
        }
        Ok(ComputerAllowed {})
    }
}
