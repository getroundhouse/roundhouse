//! Worker-initiated bidirectional streams carry metrics. Hub-initiated
//! calls and the worker's terminal feeds have their own readers.

use std::sync::{Arc, Weak};
use std::time::Duration;

use protocol::model::{InstanceId, ProjectId, WorkspaceId};
use protocol::worker::metrics::{Batch, MAX_FRAME, Receipt};
use telemetry::MetricRate;
use tokio::time::{Instant, timeout};

use super::{Carrier, Serves, WorkerLink, WorkerLinkId};
use crate::hub::Hub;
use crate::store::metrics::{Collection, Readings};

struct Source {
    worker: String,
    link: WorkerLinkId,
    workspace: WorkspaceId,
    instance: InstanceId,
    project: ProjectId,
    connected: Instant,
}

impl WorkerLink {
    pub(crate) fn metric_source(&self) -> Option<String> {
        let Carrier::Dialed(connection) = &self.carrier else { return None };
        self.streams.get()?;
        Some(connection_iroh::remote_key(connection))
    }

    pub(super) fn receive_metrics(self: &Arc<Self>, hub: &Arc<Hub>, serves: &Serves, instance: &InstanceId) {
        let Serves::Workspace { id, project } = serves else { return };
        let Carrier::Dialed(connection) = &self.carrier else { return };
        let Some(worker) = self.metric_source() else { return };
        let source = Source {
            worker,
            link: self.id,
            workspace: id.clone(),
            instance: instance.clone(),
            project: project.clone(),
            connected: Instant::now(),
        };
        let (link, hub, connection) = (self.clone(), Arc::downgrade(hub), connection.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = link.wait_closed() => (),
                () = source.receive(hub, connection) => (),
            }
        });
    }
}

impl Source {
    #[expect(clippy::disallowed_methods, reason = "pace the dedicated telemetry reader independently of chat traffic")]
    async fn receive(self, hub: Weak<Hub>, connection: connection_iroh::Connection) {
        let mut rate = MetricRate::default();
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let Ok(Ok(bytes)) = timeout(Duration::from_secs(5), recv.read_to_end(MAX_FRAME)).await else {
                continue;
            };
            let delay = rate.reserve(Instant::now().into_std(), bytes.len());
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            let Some(hub) = hub.upgrade() else { return };
            let receipt = self.record(&hub, &bytes).await;
            if let Ok(reply) = rrpc::encode(receipt)
                && send.write_all(&reply).await.is_ok()
            {
                let _ = send.finish();
            }
        }
    }

    async fn record(&self, hub: &Hub, bytes: &[u8]) -> Receipt {
        let Ok(batch) = rrpc::decode::<Batch>(bytes) else { return Receipt::Rejected };
        if batch.sequence == 0 || batch.age_ms >= 300_000 {
            return Receipt::Rejected;
        }
        if hub.running_worker(&self.workspace).is_none_or(|link| link.id != self.link) {
            return Receipt::Retry;
        }
        let runs = hub.runs_on_worker(&self.workspace, self.link);
        let Some(points) = Readings::from_otlp(&batch.otlp, &runs) else { return Receipt::Rejected };
        // A greeting or launch can race the first collection. Once the hub
        // has had time to attach, a stopped agent mustn't block live peers.
        if points.unmatched && (batch.age_ms < 2_000 || self.connected.elapsed() < Duration::from_secs(2)) {
            return Receipt::Retry;
        }
        if points.is_empty() {
            return Receipt::Rejected;
        }
        let input = Collection {
            worker: self.worker.clone(),
            instance: self.instance.clone(),
            workspace: self.workspace.clone(),
            project: self.project.clone(),
            sequence: batch.sequence,
            dropped: batch.dropped,
            received_ms: hub.now_ms(),
            age_ms: batch.age_ms.cast_signed(),
            points,
        };
        if hub.metrics.record(input).await { Receipt::Committed } else { Receipt::Retry }
    }
}
