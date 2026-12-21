use std::time::Instant;

use protocol::client::projects::{ProjectsClient, RPC_TIMEOUT, Rename, RenameOutcome};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ProjectId;
use rrpc::{CommandReply, Result};

use crate::{ClientError, Connection, Hub};

impl Connection {
    pub fn send_project_rename(&self, request: Rename) -> Result<RenameOutcome> {
        let until = Instant::now() + RPC_TIMEOUT;
        let call = ProjectsClient::new(self.ready_application()?.client(until)).rename(request);
        let mut attempt = self.inner.lasting.lock().recorder.begin::<Rename>(false);
        let result = call.enqueue().and_then(CommandReply::wait);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(&ClientError::from(*error));
        }
        result
    }

    pub(super) fn save_project_name(&self, project: ProjectId, name: String) -> crate::Result<()> {
        match self.send_project_rename(Rename { project, name })? {
            RenameOutcome::Renamed => Ok(()),
            RenameOutcome::ProjectMissing => Err(ApiError::new(ErrorCode::NotFound, "No such project.").into()),
            RenameOutcome::EmptyName | RenameOutcome::ControlCharacter => {
                Err(ApiError::new(ErrorCode::InvalidRequest, "Give the project a name.").into())
            }
        }
    }
}

impl Hub {
    pub fn rename_project(&self, id: ProjectId, name: String) -> crate::Reply<()> {
        self.start(move |connection| connection.save_project_name(id, name))
    }
}
