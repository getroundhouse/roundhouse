use std::time::Instant;

use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome, WorkspacesClient};
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{SessionId, TitleError, WorkspaceId};
use rrpc::{Call, Error};

use super::{ClientError, Connection, Reply, Result};
use crate::Hub;

impl Hub {
    pub fn rename_workspace(&self, id: WorkspaceId, title: String) -> Reply<()> {
        let until = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.rename_workspace(WorkspaceRename { id, title }, until))
    }

    pub fn rename_chat(&self, id: SessionId, title: String) -> Reply<()> {
        let until = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.rename_chat(SessionRename { id, title }, until))
    }
}

impl Connection {
    pub fn workspace_rename(&self, id: &WorkspaceId, title: &str) -> Result<()> {
        self.rename_workspace(WorkspaceRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    pub fn session_rename(&self, id: &SessionId, title: &str) -> Result<()> {
        self.rename_chat(SessionRename { id: id.clone(), title: title.to_owned() }, Instant::now() + RPC_TIMEOUT)
    }

    fn rename_workspace(&self, request: WorkspaceRename, until: Instant) -> Result<()> {
        // Goes at client protocol 7. A JSON reply still supplies the whole workspace to the record cache.
        let Some(client) = self.application_client() else {
            return self.call(request)?.title.map(drop).ok_or_else(|| Error::Malformed.into());
        };
        self.rename::<WorkspaceRename>(WorkspacesClient::new(client.clone()).rename(request), until)
    }

    fn rename_chat(&self, request: SessionRename, until: Instant) -> Result<()> {
        // Goes at client protocol 7. A JSON reply still supplies the whole chat to the record cache.
        let Some(client) = self.application_client() else {
            return self.call(request)?.title.map(drop).ok_or_else(|| Error::Malformed.into());
        };
        self.rename::<SessionRename>(ChatsClient::new(client.clone()).rename(request), until)
    }

    fn rename<R>(&self, call: Call<RenameOutcome>, until: Instant) -> Result<()> {
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        let result = call.until(until).enqueue().and_then(rrpc::Pending::wait).map_err(ClientError::from);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(error);
        }
        drop(attempt);
        match result? {
            RenameOutcome::Renamed => Ok(()),
            RenameOutcome::Missing => Err(ApiError::new(ErrorCode::NotFound, "The record no longer exists.").into()),
            RenameOutcome::EmptyTitle => Err(ApiError::from(TitleError::Empty).into()),
            RenameOutcome::TitleTooLong { maximum } => {
                let most = usize::try_from(maximum).map_err(|_| Error::Malformed)?;
                Err(ApiError::from(TitleError::TooLong { most }).into())
            }
        }
    }
}
