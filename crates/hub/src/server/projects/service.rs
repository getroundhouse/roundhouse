use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::client::projects::{Change, ProjectList, Projects, Rename, RenameOutcome};
use protocol::client_to_hub::ClientToHub;
use rrpc::{Context, Error, Feed, HandlerResult, Reply, Result};
use rrpc_runtime::{Limits, Server};
use tokio::sync::{Mutex, watch};

use crate::hub::projects::changes;
use crate::hub::{Counted, Hub, off_thread};
use crate::incoming::ClientAccess;
use crate::server::Connection;
use crate::server::rpc::Service;
use crate::store::{Renaming, SavedRename};

// Goes at client protocol 8. Only 6 needs a separate Projects router. Client 7 uses the same handlers below.
pub(in crate::server) fn server(hub: Arc<Hub>, connection: &Connection) -> Server {
    let limits = Limits::default();
    let service = Service {
        hub,
        access: connection.access.clone(),
        limits,
        paired: None,
        activity: connection.in_use.reports.clone(),
    };
    Server::new(ClientToHub::server(service), limits)
}

impl Projects for Service {
    async fn rename(&self, cx: Context, request: Rename) -> HandlerResult<RenameOutcome> {
        let count = Counted::request(&self.hub);
        let id = cx.operation()?.id();
        let key = self.access.rename_key(id.key(), Some(id.issued_ms()), &request).map_err(|e| failure(e.code))?;
        // Leave room for the largest revision and the numbered CBOR reply envelope.
        let accepted = RenameOutcome::Renamed { name: request.name.trim().to_owned() };
        self.limits.check_reply(cx.method(), &Reply::committed(accepted, u64::MAX))?;
        let (hub, access, deadline) = (self.hub.clone(), self.access.clone(), cx.deadline());
        let result = off_thread(move || {
            // Shutdown must still see an admitted write while its caller is gone.
            let _count = count;
            hub.rename_on_writer(&access, &request, Some(&key), Some(deadline))
        })
        .await
        .map_err(|e| failure(e.code))?;
        match result {
            Renaming::TimedOut => Err(Error::Timeout),
            Renaming::Applied(project) => {
                cx.committed(RenameOutcome::Renamed { name: project.name }, project.rev.get())
            }
            Renaming::Recorded(SavedRename::Renamed { name, revision }) => {
                cx.committed(RenameOutcome::Renamed { name }, revision.get())
            }
            Renaming::Recorded(SavedRename::EmptyName) => cx.reply(RenameOutcome::EmptyName),
            Renaming::Recorded(SavedRename::ControlCharacter) => cx.reply(RenameOutcome::ControlCharacter),
            Renaming::Recorded(SavedRename::ProjectMissing) => cx.reply(RenameOutcome::ProjectMissing),
            Renaming::Historical => Err(Error::Unavailable),
        }
    }

    async fn summaries(&self, cx: Context) -> Result<Feed<ProjectList, Change>> {
        let _count = Counted::request(&self.hub);
        let waiting = self.hub.project_changes();
        let list = self.hub.project_summaries(&self.access).await.map_err(|e| failure(e.code))?;
        let through = list.through.get();
        if !cx.watching() {
            return Ok(Feed::new(list, through));
        }
        let feed = Feed::new(list.clone(), through);
        let following = Arc::new(Mutex::new(Following {
            hub: self.hub.clone(),
            access: self.access.clone(),
            previous: list,
            waiting,
        }));
        Ok(feed.follow(move || {
            let following = following.clone();
            async move { following.lock().await.next().await }
        }))
    }
}

struct Following {
    hub: Arc<Hub>,
    access: ClientAccess,
    previous: ProjectList,
    waiting: watch::Receiver<()>,
}

impl Following {
    async fn next(&mut self) -> Result<rrpc::Change<Change>> {
        loop {
            self.waiting.changed().await.map_err(|_| Error::Disconnected)?;
            let list = self.hub.project_summaries(&self.access).await.map_err(|e| failure(e.code))?;
            if list.through <= self.previous.through {
                continue;
            }
            let through = list.through.get();
            let change = changes(&self.previous, &list);
            self.previous = list;
            return Ok(match change {
                Some(value) => rrpc::Change::Value { value, through },
                None => rrpc::Change::Progress(through),
            });
        }
    }
}

fn failure(code: ErrorCode) -> Error {
    match code {
        ErrorCode::Conflict => Error::Conflict,
        ErrorCode::Unauthorized => Error::Unauthorized,
        ErrorCode::Unavailable => Error::Unavailable,
        ErrorCode::InvalidRequest => Error::Malformed,
        ErrorCode::Internal
        | ErrorCode::Unknown
        | ErrorCode::NotFound
        | ErrorCode::NameTaken
        | ErrorCode::Worker
        | ErrorCode::NeedsForce
        | ErrorCode::VersionMismatch
        | ErrorCode::Unsupported => Error::Internal,
    }
}
