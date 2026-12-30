use std::sync::Arc;

use hub_scheduling::{Agents, InMemory, Stream, Work};
use parking_lot::Mutex;
use tokio::sync::{mpsc, watch};

use super::handle::{Ask, SchedulerHandle};

/// Readers can observe a chat without keeping its task alive.
pub(crate) struct Running {
    pub(crate) work: watch::Receiver<Work>,
    end: watch::Sender<()>,
    admission: Arc<Admission>,
    agents: Agents,
    observed: Arc<Mutex<(InMemory, Stream)>>,
}

pub(super) struct Admission {
    asks: Mutex<mpsc::Sender<Ask>>,
    callers: watch::Sender<()>,
    wake: watch::Sender<()>,
}

impl Admission {
    pub(super) fn new(asks: mpsc::Sender<Ask>) -> (Arc<Self>, SchedulerHandle, watch::Receiver<()>) {
        let (callers, first) = watch::channel(());
        let (wake, woken) = watch::channel(());
        let handle = SchedulerHandle { asks: asks.clone(), wake: wake.clone(), _caller: first };
        (Arc::new(Self { asks: Mutex::new(asks), callers, wake }), handle, woken)
    }

    pub(super) async fn unused(&self) {
        self.callers.closed().await;
    }

    /// A new handle either pins this owner or finds admission closed and waits for its successor.
    /// A caller may have queued a command and left while the owner was deciding.
    pub(super) fn release(
        &self,
        asked: &mut mpsc::Receiver<Ask>,
        woken: &watch::Receiver<()>,
        workspace: &crate::lifecycle::Observer,
    ) -> bool {
        let _admission = self.asks.lock();
        if self.callers.receiver_count() != 0
            || !asked.is_empty()
            || woken.has_changed().unwrap_or(false)
            || workspace.view.has_changed().unwrap_or(false)
        {
            return false;
        }
        asked.close();
        true
    }
}

impl Running {
    pub(super) fn new(
        work: watch::Receiver<Work>,
        end: watch::Sender<()>,
        admission: Arc<Admission>,
        agents: Agents,
        observed: Arc<Mutex<(InMemory, Stream)>>,
    ) -> Self {
        Self { work, end, admission, agents, observed }
    }

    pub(crate) fn handle(&self) -> Option<SchedulerHandle> {
        let asks = self.admission.asks.lock();
        (!asks.is_closed()).then(|| SchedulerHandle {
            asks: asks.clone(),
            wake: self.admission.wake.clone(),
            _caller: self.admission.callers.subscribe(),
        })
    }

    pub(crate) fn scheduling_facts(&self) -> (InMemory, Agents, Stream) {
        let (memory, stream) = self.observed.lock().clone();
        (memory, self.agents.clone(), stream)
    }

    pub(crate) fn finish(&self) {
        self.end.send_replace(());
    }

    pub(crate) async fn finished(&self) {
        self.end.closed().await;
    }
}
