use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::projects::{ProjectList, ProjectsClient, RPC_TIMEOUT, Rename, RenameOutcome};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{DeviceId, HubKey, ProjectId, Rev};
use rrpc::{Error, Pending, Result};

use crate::client::lists::Watches;
use crate::{ClientError, Connection, Hub};

/// The dialer runs these futures on its existing runtime. Dropping the handle cancels the wait.
pub type Work = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Scheduled = Box<dyn Send + Sync>;

/// Every admitted device sees all projects. Only keys proved by the transport identify that scope.
#[derive(PartialEq, Eq)]
pub(in crate::client) struct Scope {
    hub: HubKey,
    caller: DeviceId,
}

pub(in crate::client) struct ProjectLink {
    pub(in crate::client) scope: Arc<Scope>,
    pub(in crate::client) watches: Watches,
    client: rrpc::Client,
    start: fn(Work) -> std::io::Result<Scheduled>,
}

impl ProjectLink {
    pub(in crate::client) fn on(
        hub: HubKey,
        caller: DeviceId,
        client: rrpc::Client,
        start: fn(Work) -> std::io::Result<Scheduled>,
    ) -> Self {
        Self { scope: Arc::new(Scope { hub, caller }), watches: Watches::default(), client, start }
    }

    pub(in crate::client) fn client(&self, deadline: Instant) -> rrpc::Client {
        self.client.clone().until(deadline)
    }

    pub(in crate::client) fn schedule(&self, work: Work) -> Result<Scheduled> {
        (self.start)(work).map_err(|_| Error::Internal)
    }
}

impl Connection {
    pub(in crate::client) fn project_link(&self) -> Result<&ProjectLink> {
        if self.is_disconnected() {
            return Err(Error::Disconnected);
        }
        self.inner.projects.get().ok_or(Error::Unsupported)
    }

    pub fn send_project_rename(&self, request: Rename) -> Result<RenameOutcome> {
        let until = Instant::now() + RPC_TIMEOUT;
        let call = ProjectsClient::new(self.project_link()?.client(until)).rename(request);
        let mut attempt = self.inner.lasting.lock().recorder.begin::<Rename>(false);
        let result = call.enqueue().and_then(Pending::wait);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(&ClientError::from(*error));
        }
        result
    }

    /// A finite read with no watch. An older hub cannot prove a minimum revision for this list.
    pub fn project_summaries(&self, through: Rev) -> Result<ProjectList> {
        let list = self.list_snapshot::<ProjectList>(Some(through))?;
        if list.through < through {
            return Err(Error::Lagged);
        }
        Ok(list)
    }

    pub(super) fn save_project_name(&self, project: ProjectId, name: String) -> crate::Result<()> {
        match self.send_project_rename(Rename { project, name })? {
            RenameOutcome::Renamed(_) => Ok(()),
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
