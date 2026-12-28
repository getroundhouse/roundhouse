//! What the hub has of each instance's Worker 7, from its start to its last connection.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::InstanceId;
use protocol::worker::v7::WorkerV7;
use rrpc::Error;
use rrpc_runtime::Connection;
use tokio::sync::{oneshot, watch};

use super::WorkerLinkV7;
use super::stopping::shutting_down;
use super::workspace_workers_v7::Start;
use crate::worker_link::WorkerLinkId;

#[derive(Default)]
pub(super) struct InstanceWorker {
    /// The last dial admitted, or what the next has to come after. Kept once its connection closes, since an earlier
    /// dial can still be waiting to present its ticket.
    newest: Option<WorkerLinkId>,
    connection: Weak<Connection<WorkerV7>>,
    /// Nothing has taken it yet.
    waiting: Option<WorkerLinkV7>,
    /// Taken up for a workspace.
    held: Option<Arc<WorkerLinkV7>>,
    start: Option<Arc<Start>>,
}

impl InstanceWorker {
    fn is_connected(&self, id: WorkerLinkId) -> bool {
        self.newest == Some(id) && self.connection.upgrade().is_some_and(|connection| !connection.is_stopped())
    }

    /// The link its workspace uses, unless its worker has dropped it or dialed again since.
    fn in_use(&self) -> Option<&Arc<WorkerLinkV7>> {
        self.held.as_ref().filter(|link| self.is_connected(link.id()))
    }

    /// Its last link, whose connection may still be open.
    pub(super) fn take_link(&mut self) -> Option<Arc<WorkerLinkV7>> {
        // A worker that has dialed again has its newer link waiting.
        self.waiting.take().map(Arc::new).or(self.held.take())
    }

    /// Its last start, which can be given up on alone. The default is for an instance this hub has started nothing on.
    pub(super) fn start(&self) -> Arc<Start> {
        self.start.clone().unwrap_or_default()
    }

    pub(super) fn disconnect(&self) {
        if let Some(connection) = self.connection.upgrade() {
            connection.close(Error::Disconnected);
        }
    }
}

pub(super) struct Links {
    /// `None` once the hub is leaving, so a worker that finishes dialing later has nowhere to leave a link, and no
    /// start begins that nobody would give up on. A link also keeps the hub alive.
    instances: Mutex<Option<HashMap<InstanceId, InstanceWorker>>>,
    arrived: watch::Sender<u64>,
}

impl Default for Links {
    fn default() -> Self {
        Self { instances: Mutex::new(Some(HashMap::new())), arrived: watch::Sender::default() }
    }
}

impl Links {
    /// `None` if the hub is leaving or has nothing of the instance's worker.
    fn of<T>(&self, instance: &InstanceId, read: impl FnOnce(&mut InstanceWorker) -> T) -> Option<T> {
        self.instances.lock().as_mut()?.get_mut(instance).map(read)
    }

    fn change<T>(&self, instance: &InstanceId, change: impl FnOnce(&mut InstanceWorker) -> T) -> Result<T, ApiError> {
        let mut instances = self.instances.lock();
        Ok(change(instances.as_mut().ok_or_else(shutting_down)?.entry(instance.clone()).or_default()))
    }

    /// The receiver hears if the start is given up on.
    pub(super) fn begin(&self, instance: &InstanceId) -> Result<(Arc<Start>, oneshot::Receiver<()>), ApiError> {
        let (start, given_up) = Start::new();
        self.change(instance, |worker| worker.start = Some(start.clone()))?;
        Ok((start, given_up))
    }

    /// Whether this hub started the instance's worker, rather than an earlier one.
    pub(super) fn started_here(&self, instance: &InstanceId) -> bool {
        self.of(instance, |worker| worker.start.is_some()).unwrap_or_default()
    }

    /// Leaves out whatever dialed before the instance was cleared, so the next link is that of the worker about to
    /// start.
    pub(super) fn starting(&self, instance: &InstanceId) -> Result<(), ApiError> {
        self.change(instance, |worker| {
            let (newest, start) = (Some(WorkerLinkId::next()), worker.start.take());
            *worker = InstanceWorker { newest, start, ..InstanceWorker::default() };
        })
    }

    /// Whether the dial can be admitted, which it can't once a newer one has been.
    pub(super) fn admits(&self, instance: &InstanceId, id: WorkerLinkId) -> bool {
        let instances = self.instances.lock();
        let Some(instances) = instances.as_ref() else { return false };
        instances.get(instance).and_then(|worker| worker.newest).is_none_or(|newest| newest < id)
    }

    /// Ends the instance's last connection as this one takes its place.
    pub(super) fn admitted(&self, instance: &InstanceId, id: WorkerLinkId) {
        // On an error the hub is leaving, and the dial finds that out as it connects.
        let _ = self.change(instance, |worker| {
            worker.disconnect();
            worker.newest = Some(id);
            worker.connection = Weak::new();
        });
    }

    /// `None` if a newer dial was admitted while this one was being told so, or the hub is leaving.
    pub(super) fn connect<E>(
        &self,
        instance: &InstanceId,
        id: WorkerLinkId,
        start: impl FnOnce() -> Result<(WorkerLinkV7, Weak<Connection<WorkerV7>>), E>,
    ) -> Result<Option<WorkerLinkV7>, E> {
        let connected = self.of(instance, |worker| {
            if worker.newest != Some(id) {
                return Ok(None);
            }
            let (link, connection) = start()?;
            worker.connection = connection;
            Ok(Some(link))
        });
        connected.unwrap_or(Ok(None))
    }

    pub(super) fn is_connected(&self, instance: &InstanceId, id: WorkerLinkId) -> bool {
        self.of(instance, |worker| worker.is_connected(id)).unwrap_or_default()
    }

    pub(super) fn arrive(&self, link: WorkerLinkV7) {
        let (instance, id) = (link.instance().clone(), link.id());
        self.of(&instance, |worker| {
            if worker.newest == Some(id) {
                worker.waiting = Some(link);
            }
        });
        self.arrived.send_modify(|count| *count = count.wrapping_add(1));
    }

    pub(super) async fn take(&self, instance: &InstanceId, within: Duration) -> Option<WorkerLinkV7> {
        let mut arrived = self.arrived.subscribe();
        let waiting = async {
            loop {
                let link = {
                    let mut instances = self.instances.lock();
                    let worker = instances.as_mut()?.get_mut(instance);
                    worker.and_then(|worker| worker.waiting.take().filter(|link| worker.is_connected(link.id())))
                };
                if link.is_some() {
                    return link;
                }
                arrived.changed().await.ok()?;
            }
        };
        tokio::time::timeout(within, waiting).await.ok().flatten()
    }

    /// Has the instance's workspace use the link.
    pub(super) fn hold(&self, link: WorkerLinkV7) -> Result<Arc<WorkerLinkV7>, ApiError> {
        let link = Arc::new(link);
        self.change(link.instance(), |worker| worker.held = Some(link.clone()))?;
        Ok(link)
    }

    /// Unless another has replaced it.
    pub(super) fn let_go(&self, link: &Arc<WorkerLinkV7>) {
        self.of(link.instance(), |worker| worker.held.take_if(|held| Arc::ptr_eq(held, link)));
    }

    /// The link the instance's workspace uses, while it's connected.
    pub(super) fn held(&self, instance: &InstanceId) -> Option<Arc<WorkerLinkV7>> {
        self.of(instance, |worker| worker.in_use().cloned()).flatten()
    }

    /// Every workspace's link that's connected.
    pub(super) fn all_held(&self) -> Vec<Arc<WorkerLinkV7>> {
        let instances = self.instances.lock();
        instances.iter().flat_map(HashMap::values).filter_map(InstanceWorker::in_use).cloned().collect()
    }

    /// Forgets the instance's worker and closes its connection.
    pub(super) fn retire(&self, instance: &InstanceId) {
        let retired = self.instances.lock().as_mut().and_then(|instances| instances.remove(instance));
        if let Some(worker) = retired {
            worker.disconnect();
        }
    }

    /// Gives out no more links and begins no more starts. Returns every instance that may have a worker, whose
    /// connections stay open.
    pub(super) fn refuse(&self) -> HashMap<InstanceId, InstanceWorker> {
        let instances = self.instances.lock().take().unwrap_or_default();
        self.arrived.send_modify(|count| *count = count.wrapping_add(1));
        instances
    }

    #[cfg(test)]
    pub(super) fn last_start(&self, instance: &InstanceId) -> InstanceWorker {
        let start = self.of(instance, |worker| worker.start.clone()).flatten();
        InstanceWorker { start, ..InstanceWorker::default() }
    }
}
