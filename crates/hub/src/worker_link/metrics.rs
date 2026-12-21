//! Worker-initiated bidirectional streams carry metrics. Hub-initiated
//! calls and the worker's terminal feeds have their own readers.

use std::sync::{Arc, Weak};
use std::time::Duration;

use hub_telemetry::{Collection, Location, Readings};
use protocol::model::{InstanceId, ProjectId, WorkspaceId};
use protocol::telemetry::BatchRate;
use protocol::worker::metrics::{Batch, MAX_FRAME, Receipt};
use tokio::time::{Instant, timeout};

use super::{Carrier, Serves, WorkerLink, WorkerLinkId};
use crate::hub::Hub;

struct Source {
    worker: String,
    link: WorkerLinkId,
    workspace: WorkspaceId,
    instance: InstanceId,
    project: ProjectId,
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
        let mut rate = BatchRate::default();
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let Ok(Ok(bytes)) = timeout(Duration::from_secs(5), recv.read_to_end(MAX_FRAME)).await else {
                continue;
            };
            while let Err(delay) = rate.try_take(Instant::now().into_std(), bytes.len()) {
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
        // A replay can precede chat recovery or outlive a run. Match the run to a chat only at read time.
        let Some(points) = Readings::from_otlp(&batch.otlp) else { return Receipt::Rejected };
        let input = Collection {
            source: self.worker.clone(),
            location: Some(Location {
                instance: self.instance.clone(),
                workspace: self.workspace.clone(),
                project: self.project.clone(),
            }),
            sequence: batch.sequence,
            dropped: batch.dropped,
            received_ms: hub.now_ms(),
            age_ms: batch.age_ms.cast_signed(),
            points,
        };
        if hub.telemetry.record(input).await { Receipt::Committed } else { Receipt::Retry }
    }
}

#[tokio::test]
async fn a_worker_can_replay_every_run_before_the_hub_has_restored_its_chats() {
    use hub_telemetry::Target;
    use hub_telemetry::testing::memory_batch;
    use protocol::model::RunId;

    use crate::hub::tests::{hub_in, stand_in_worker};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = stand_in_worker(&hub);
    let source = Source {
        worker: "worker".into(),
        link: link.id,
        instance: "i".into(),
        workspace: "w".into(),
        project: "p".into(),
    };
    let batch = Batch { sequence: 1, age_ms: 8000, dropped: None, otlp: memory_batch().into() };
    let bytes = rrpc::encode(batch).unwrap();

    assert_eq!(source.record(&hub, &bytes).await, Receipt::Committed);

    for (run, expected) in [(7, 100), (8, 200)] {
        let target = Target {
            worker: source.worker.clone(),
            instance: source.instance.clone(),
            workspace: source.workspace.clone(),
            run: Some(RunId::new(run)),
        };
        assert_eq!(hub.telemetry.latest(target).await.unwrap().resident_bytes, Some(expected));
    }
}
