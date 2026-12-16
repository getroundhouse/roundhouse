use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use protocol::client::projects::{ProjectList, ProjectsClient, RPC_TIMEOUT, Rename, RenameOutcome};
use protocol::client::records::ProjectRename;
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::{ClientToHub, INITIAL_READ};
use protocol::model::{DeviceId, HubKey, ProjectId, Rev};
use rrpc::{Error, Pending, Prepared, Reply, Result};

use super::watch::Watches;
use crate::{ClientError, Connection, Hub};

/// The dialer runs these futures on its existing runtime. Dropping the handle cancels the wait.
pub type Work = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Scheduled = Box<dyn Send + Sync>;

/// Every admitted device sees all projects. Only keys proved by the transport identify that scope.
#[derive(PartialEq, Eq)]
pub(super) struct Scope {
    hub: HubKey,
    caller: DeviceId,
}

pub struct ProjectLink {
    pub(super) scope: Arc<Scope>,
    pub(super) watches: Watches,
    client: rrpc::Client,
    start: fn(Work) -> std::io::Result<Scheduled>,
}

impl ProjectLink {
    pub fn new(
        hub: HubKey,
        caller: DeviceId,
        link: impl rrpc::Link,
        start: fn(Work) -> std::io::Result<Scheduled>,
    ) -> Self {
        Self {
            scope: Arc::new(Scope { hub, caller }),
            watches: Watches::default(),
            client: ClientToHub::client(link),
            start,
        }
    }

    pub(super) fn client(&self, deadline: Instant) -> ProjectsClient {
        ProjectsClient::new(self.client.clone().until(deadline))
    }

    pub(super) fn schedule(&self, work: Work) -> Result<Scheduled> {
        (self.start)(work).map_err(|_| Error::Internal)
    }

    fn snapshot(&self, through: Rev, until: Instant) -> Result<ProjectList> {
        let read = self.client(until).summaries().at_least(through.get());
        let (send, recv) = flume::bounded(1);
        let _running = self.schedule(Box::pin(async move {
            let _ = send.try_send(read.snapshot().await);
        }))?;
        recv.recv_deadline(until).map_err(|error| match error {
            flume::RecvTimeoutError::Timeout => Error::Timeout,
            flume::RecvTimeoutError::Disconnected => Error::Disconnected,
        })?
    }
}

/// A retry keeps the same authenticated endpoints, original spelling, operation ID and expiry.
/// It can only be sent on a connection that agreed to the same service.
pub struct PreparedRename {
    scope: Arc<Scope>,
    rename: Prepared<RenameOutcome>,
    attempted: AtomicBool,
}

#[cfg(any(test, feature = "testing"))]
impl PreparedRename {
    pub fn id(&self) -> &rrpc::OperationId {
        self.rename.id()
    }
}

impl Connection {
    pub(super) fn project_link(&self) -> Result<&ProjectLink> {
        if self.is_disconnected() {
            return Err(Error::Disconnected);
        }
        self.inner.projects.get().ok_or(Error::Unsupported)
    }

    pub fn prepare_project_rename(&self, request: Rename) -> Result<PreparedRename> {
        let link = self.project_link()?;
        let rename = ProjectsClient::new(link.client.clone()).prepare_rename(request)?;
        Ok(PreparedRename { scope: link.scope.clone(), rename, attempted: AtomicBool::new(false) })
    }

    /// Blocks a caller thread for one attempt. A later retry gets a fresh wait with the same operation ID.
    pub fn send_project_rename(&self, prepared: &PreparedRename) -> Result<Reply<RenameOutcome>> {
        let until = Instant::now() + RPC_TIMEOUT;
        let link = self.project_link()?;
        if link.scope != prepared.scope {
            return Err(Error::Unauthorized);
        }
        // An edit already outside the retry window doesn't count as an attempt in Performance Stats.
        prepared.rename.id().validate()?;
        let call = prepared.rename.send_on(&link.client).until(until).with_reply();
        let retry = prepared.attempted.swap(true, Ordering::Relaxed);
        // Keep both transports under the same name in Performance Stats.
        let mut attempt = self.inner.lasting.lock().recorder.begin::<ProjectRename>(retry);
        let result = call.enqueue().and_then(Pending::wait);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(&client_error(*error));
        }
        result
    }

    /// A finite read with no watch. An older hub cannot prove a minimum revision for this list.
    pub fn project_summaries(&self, through: Rev) -> Result<ProjectList> {
        let until = Instant::now() + INITIAL_READ;
        let list = self.project_link()?.snapshot(through, until)?;
        if list.through < through {
            return Err(Error::Lagged);
        }
        Ok(list)
    }

    pub(super) fn save_project_name(&self, project: ProjectId, name: String) -> crate::Result<()> {
        // Goes at client protocol 7 if it requires Projects. Choose once, before preparing the
        // operation. Even an Unsupported reply after dispatch cannot authorize another write.
        if self.inner.projects.get().is_none() {
            self.call(ProjectRename { id: project, name })?;
            return Ok(());
        }
        let call = self.prepare_project_rename(Rename { project, name }).map_err(client_error)?;
        let answer = self.send_project_rename(&call).map_err(client_error)?;
        match answer.value {
            RenameOutcome::Renamed { .. } => Ok(()),
            RenameOutcome::ProjectMissing => Err(ApiError::new(ErrorCode::NotFound, "No such project.").into()),
            RenameOutcome::EmptyName | RenameOutcome::ControlCharacter => {
                Err(ApiError::new(ErrorCode::InvalidRequest, "Give the project a name.").into())
            }
        }
    }
}

impl Hub {
    /// Each Settings save is a new edit. Only a caller retaining a prepared rename can replay it.
    pub fn rename_project(&self, id: ProjectId, name: String) -> crate::Reply<()> {
        self.start(move |connection| connection.save_project_name(id, name))
    }
}

fn client_error(error: Error) -> ClientError {
    let code = match error {
        Error::Unauthorized => ErrorCode::Unauthorized,
        Error::Conflict => ErrorCode::Conflict,
        Error::TooLarge => ErrorCode::InvalidRequest,
        Error::Unsupported | Error::Incompatible => ErrorCode::Unsupported,
        Error::Timeout => return ClientError::Io(std::io::ErrorKind::TimedOut.into()),
        Error::Disconnected => return ClientError::Disconnected,
        Error::Internal | Error::Malformed => ErrorCode::Internal,
        Error::Overloaded | Error::Unavailable | Error::Expired | Error::Lagged | Error::GenerationLost => {
            ErrorCode::Unavailable
        }
    };
    ApiError::new(code, error.to_string()).into()
}
