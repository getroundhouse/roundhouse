use std::time::Instant;

use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome, WorkspacesClient};
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{RecordKey, Rev, SessionId, Title, TitleError, WorkspaceId};
use rrpc::{Call, Error};

use super::{ClientError, Connection, Reply, Result, Visibility};
use crate::Hub;

pub struct Renamed {
    pub title: Title,
    pub revision: Rev,
    pub visibility: Visibility,
}

impl Hub {
    pub fn rename_workspace(&self, id: WorkspaceId, title: String) -> Reply<Renamed> {
        let until = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.rename_workspace(WorkspaceRename { id, title }, until))
    }

    pub fn rename_chat(&self, id: SessionId, title: String) -> Reply<Renamed> {
        let until = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.rename_chat(SessionRename { id, title }, until))
    }
}

impl Connection {
    pub fn workspace_rename(&self, id: &WorkspaceId, title: &str) -> Result<Renamed> {
        self.rename_workspace(WorkspaceRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    pub fn session_rename(&self, id: &SessionId, title: &str) -> Result<Renamed> {
        self.rename_chat(SessionRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    fn rename_workspace(&self, request: WorkspaceRename, until: Instant) -> Result<Renamed> {
        let key = RecordKey::Workspace { id: request.id.clone() };
        // Goes at client protocol 7. Choose once before dispatch, even if the service refuses the call.
        let Some(client) = self.application_client() else {
            let row = self.call(request)?;
            return Ok(self.renamed(&key, row.title.ok_or(Error::Malformed)?, row.rev, until));
        };
        self.rename::<WorkspaceRename>(WorkspacesClient::new(client.clone()).rename(request), &key, until)
    }

    fn rename_chat(&self, request: SessionRename, until: Instant) -> Result<Renamed> {
        let key = RecordKey::Session { id: request.id.clone() };
        // Goes at client protocol 7. Older hubs return the whole session.
        let Some(client) = self.application_client() else {
            let row = self.call(request)?;
            return Ok(self.renamed(&key, row.title.ok_or(Error::Malformed)?, row.rev, until));
        };
        self.rename::<SessionRename>(ChatsClient::new(client.clone()).rename(request), &key, until)
    }

    fn rename<R>(&self, call: Call<RenameOutcome>, key: &RecordKey, until: Instant) -> Result<Renamed> {
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        let result = call.until(until).with_reply().enqueue().and_then(rrpc::Pending::wait).map_err(ClientError::from);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(error);
        }
        drop(attempt);
        let reply = result?;
        match reply.value {
            RenameOutcome::Renamed { title } => {
                let revision = Rev::new(reply.revision.filter(|rev| *rev != 0).ok_or(Error::Malformed)?);
                Ok(self.renamed(key, title, revision, until))
            }
            RenameOutcome::Missing => Err(ApiError::new(ErrorCode::NotFound, "The record no longer exists.").into()),
            RenameOutcome::EmptyTitle => Err(ApiError::from(TitleError::Empty).into()),
            RenameOutcome::TitleTooLong { maximum } => {
                let most = usize::try_from(maximum).map_err(|_| Error::Malformed)?;
                Err(ApiError::from(TitleError::TooLong { most }).into())
            }
        }
    }

    fn renamed(&self, key: &RecordKey, title: Title, revision: Rev, until: Instant) -> Renamed {
        let visibility = self.inner.folding.visibility(self, key, revision, until);
        Renamed { title, revision, visibility }
    }
}
