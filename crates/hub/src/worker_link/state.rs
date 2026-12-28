use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use protocol::Build;
use protocol::model::WorkspaceId;
use protocol::telemetry::BatchRate;
use tokio::sync::{Notify, watch};

use super::{HeldValues, Serves, WorkerLink};
use crate::tool_servers::ServersAsSent;

/// What the hub keeps of one connection to a worker, which goes with it.
#[derive(Default)]
pub(crate) struct LinkState {
    serves: OnceLock<Serves>,
    build: OnceLock<String>,
    ending: AtomicBool,
    pub(super) under_way: Arc<AtomicUsize>,
    tool_servers: watch::Sender<ServersAsSent>,
    pub(super) metrics: Mutex<BatchRate>,
    /// What the hub wants watched of the workspace's worktrees may have changed.
    pub(crate) watches_changed: Notify,
    pub(crate) held: HeldValues,
}

impl LinkState {
    /// Before anything else has the link.
    pub(crate) fn identify(&self, serves: Serves, build: String) {
        let _ = self.serves.set(serves);
        let _ = self.build.set(build);
    }

    pub(crate) fn serves(&self) -> Option<&Serves> {
        self.serves.get()
    }

    /// Before the worker is asked to stop, so its connection closing isn't taken for a worker that's still running.
    pub(crate) fn end(&self) {
        self.ending.store(true, Ordering::SeqCst);
    }

    pub(crate) fn ending(&self) -> bool {
        self.ending.load(Ordering::SeqCst)
    }

    /// A set that changed only their names or a renewed token is the same.
    pub(super) fn has_tool_servers(&self, has: &ServersAsSent) {
        self.tool_servers.send_if_modified(|current| {
            let changed = current != has;
            current.clone_from(has);
            changed
        });
    }
}

impl WorkerLink {
    pub(crate) fn workspace(&self) -> Option<&WorkspaceId> {
        self.state().serves()?.workspace()
    }

    /// Whether it's the workspace's worker now, rather than one that has dialed again since or is being stopped.
    pub(crate) fn serves_now(&self, workspace: &WorkspaceId) -> bool {
        self.workspace() == Some(workspace) && self.is_open()
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.state().ending() && self.rpc().is_ok()
    }

    pub(crate) fn said_build(&self) -> Option<&str> {
        self.state().build.get().map(String::as_str)
    }

    /// Older and newer both count, so a rollback replaces a worker too. Two builds without a stamp both say `-dev`, so
    /// they count as one.
    pub(crate) fn is_another_build(&self, hub: Build) -> bool {
        self.said_build().is_some_and(|build| build != hub.version())
    }

    /// Leaves out what a chat sends its agent, which the chat's own record says.
    pub(crate) fn calls_under_way(&self) -> usize {
        self.state().under_way.load(Ordering::SeqCst)
    }

    /// Each once the worker has said it applied the set it came in, so an agent asked on this link to connect to one
    /// again finds it there.
    pub(crate) fn tool_servers(&self) -> watch::Receiver<ServersAsSent> {
        self.state().tool_servers.subscribe()
    }
}

impl fmt::Display for WorkerLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "worker link {}", self.id())?;
        self.said_build().map_or(Ok(()), |build| write!(f, " of build {build}"))
    }
}
