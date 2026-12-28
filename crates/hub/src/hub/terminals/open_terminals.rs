use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Terminal, TerminalId, WorkspaceId};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

use super::screens::Watch;
use crate::worker_link::WorkerLinkId;

#[derive(Default)]
pub(crate) struct Terminals {
    /// Held while a terminal's record changes and takes its revision, and while every record is listed, so a list has
    /// every terminal whose revision it takes in. A stored record gets that from the transaction it changes in, and
    /// one kept in memory has no transaction.
    pub(super) changing: AsyncMutex<()>,
    pub(super) known: Mutex<Known>,
}

#[derive(Default)]
pub(super) struct Known {
    pub(super) open: HashMap<TerminalId, Open>,
    /// Asked for, and not yet said by their worker to run.
    opening: HashMap<TerminalId, Opening>,
    /// Each workspace's newest connection, whose worker's list is the one that counts.
    links: HashMap<WorkspaceId, WorkerLinkId>,
}

pub(super) struct Open {
    pub(super) record: Terminal,
    pub(super) watch: Arc<Watch>,
}

type Opened = Result<Terminal, ApiError>;

struct Opening {
    workspace_id: WorkspaceId,
    waiting: Vec<oneshot::Sender<Opened>>,
}

pub(super) enum Asked<'a> {
    Open(Terminal),
    Opening(Waiting<'a>),
}

/// An open of a terminal that isn't open yet, which counts as opening until this is dropped.
pub(super) struct Waiting<'a> {
    terminals: &'a Terminals,
    id: TerminalId,
    pub(super) opened: oneshot::Receiver<Opened>,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.opened.close();
        let mut known = self.terminals.known.lock();
        if let Some(opening) = known.opening.get_mut(&self.id) {
            opening.waiting.retain(|waiting| !waiting.is_closed());
            if opening.waiting.is_empty() {
                known.opening.remove(&self.id);
            }
        }
    }
}

impl Known {
    pub(super) fn in_workspace<'a>(&'a self, id: &'a WorkspaceId) -> impl Iterator<Item = &'a Open> {
        self.open.values().filter(move |open| open.record.workspace_id == *id)
    }

    pub(super) fn follow(&mut self, workspace: &WorkspaceId, link: WorkerLinkId) {
        self.links.insert(workspace.clone(), link);
    }

    pub(super) fn follow_none(&mut self, workspace: &WorkspaceId) {
        self.links.remove(workspace);
    }

    /// Not once a newer connection has been taken up, or the worker has gone.
    pub(super) fn follows(&self, workspace: &WorkspaceId, link: WorkerLinkId) -> bool {
        self.links.get(workspace) == Some(&link)
    }

    /// Tells every open of it in the workspace how it went.
    pub(super) fn opened(&mut self, id: &TerminalId, workspace: &WorkspaceId, opened: &Opened) {
        if self.opening.get(id).is_some_and(|opening| opening.workspace_id == *workspace)
            && let Some(opening) = self.opening.remove(id)
        {
            for waiting in opening.waiting {
                // An error only means whoever asked has gone.
                let _ = waiting.send(opened.clone());
            }
        }
    }
}

impl Terminals {
    pub(crate) fn count(&self) -> usize {
        let known = self.known.lock();
        known.open.len() + known.opening.len()
    }

    pub(crate) fn open_in(&self, workspace_id: &WorkspaceId) -> bool {
        let known = self.known.lock();
        known.in_workspace(workspace_id).next().is_some()
            || known.opening.values().any(|opening| opening.workspace_id == *workspace_id)
    }

    pub(super) fn record(&self, id: &TerminalId) -> Option<Terminal> {
        self.known.lock().open.get(id).map(|open| open.record.clone())
    }

    pub(super) fn ask(&self, id: &TerminalId, workspace_id: &WorkspaceId) -> Result<Asked<'_>, ApiError> {
        let mut known = self.known.lock();
        let open = known.open.get(id).map(|open| &open.record);
        let theirs = open.map(|record| &record.workspace_id);
        let theirs = theirs.or_else(|| known.opening.get(id).map(|opening| &opening.workspace_id));
        if theirs.is_some_and(|theirs| theirs != workspace_id) {
            return Err(ApiError::new(ErrorCode::Conflict, format!("terminal {id} is another workspace's")));
        }
        if let Some(record) = open {
            return Ok(Asked::Open(record.clone()));
        }
        let (waiting, opened) = oneshot::channel();
        let opening = || Opening { workspace_id: workspace_id.clone(), waiting: Vec::new() };
        known.opening.entry(id.clone()).or_insert_with(opening).waiting.push(waiting);
        Ok(Asked::Opening(Waiting { terminals: self, id: id.clone(), opened }))
    }

    pub(crate) async fn listed_with<T>(&self, list: impl Future<Output = T>) -> (T, Vec<Terminal>) {
        let _changing = self.changing.lock().await;
        let listed = list.await;
        let records = self.known.lock().open.values().map(|open| open.record.clone()).collect();
        (listed, records)
    }
}
