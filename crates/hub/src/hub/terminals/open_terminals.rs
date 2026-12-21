use std::collections::{HashMap, HashSet};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::{Terminal, TerminalId, WorkspaceId};
use tokio::sync::{Mutex as AsyncMutex, watch};

use super::watching::Watch;
use crate::worker_link::WorkerLinkId;

#[derive(Default)]
pub(crate) struct Terminals {
    /// Held while a terminal's record changes and takes its revision, and while every record is listed, so a list has
    /// every terminal whose revision it takes in. A stored record gets that from the transaction it changes in, and
    /// one kept in memory has no transaction.
    pub(super) changing: AsyncMutex<()>,
    pub(super) open: Mutex<HashMap<TerminalId, Open>>,
    /// Each link to a worker an earlier hub left that's being asked which terminals it runs, with the terminals whose
    /// shells it said had ended meanwhile, which have no record to remove yet, so carrying on gives them none. Changed
    /// under `changing`, but for a link being added, which nothing else has heard of yet.
    pub(super) asked_what_runs: Mutex<HashMap<WorkerLinkId, HashSet<TerminalId>>>,
    #[cfg(test)]
    pub(super) pending_ends: AtomicUsize,
}

pub(super) struct Open {
    pub(super) workspace_id: WorkspaceId,
    pub(super) link: Option<WorkerLinkId>,
    pub(super) stage: Stage,
    pub(super) watch: Arc<Watch>,
}

pub(super) enum Stage {
    /// Another open of it waits on `outcome` rather than starting it too. `ended` once its shell has ended before it
    /// had a record, which the open refuses.
    Opening {
        outcome: Outcome,
        ended: bool,
    },
    Open(Terminal),
}

pub(super) type Outcome = watch::Receiver<Option<Result<Terminal, ApiError>>>;

impl Open {
    pub(super) fn new(workspace_id: WorkspaceId, link: Option<WorkerLinkId>, stage: Stage) -> Self {
        Self { workspace_id, link, stage, watch: Watch::new() }
    }

    pub(super) fn record(&self) -> Option<&Terminal> {
        let Stage::Open(record) = &self.stage else { return None };
        Some(record)
    }

    pub(super) fn on(&self, link: WorkerLinkId) -> bool {
        self.link == Some(link)
    }

    pub(super) fn opening_by(&self, noted: &Outcome) -> Option<bool> {
        match &self.stage {
            Stage::Opening { outcome, ended } if outcome.same_channel(noted) => Some(*ended),
            Stage::Opening { .. } | Stage::Open(_) => None,
        }
    }
}

impl Terminals {
    #[cfg(test)]
    pub(super) fn pending_ends(&self) -> usize {
        self.pending_ends.load(Ordering::SeqCst)
    }

    pub(crate) fn count(&self) -> usize {
        self.open.lock().len()
    }

    pub(crate) fn open_in(&self, workspace_id: &WorkspaceId) -> bool {
        self.open.lock().values().any(|open| open.workspace_id == *workspace_id)
    }

    pub(crate) async fn listed_with<T>(&self, list: impl Future<Output = T>) -> (T, Vec<Terminal>) {
        let _changing = self.changing.lock().await;
        let listed = list.await;
        let records = self.open.lock().values().filter_map(|open| open.record().cloned()).collect();
        (listed, records)
    }
}
