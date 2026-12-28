use hub_telemetry::{Collection, Location, Readings};
use protocol::model::InstanceId;
use protocol::telemetry::MAX_BATCH_BYTES;
use protocol::worker::metrics::{Batch, Receipt};
use tokio::time::Instant;

use super::{LinkState, Serves};
use crate::hub::Hub;

impl Hub {
    /// `worker` is what it's known by across its connections. The caller has checked that this connection is still its
    /// instance's.
    #[expect(clippy::disallowed_methods, reason = "holds a worker that sends faster than its share to its pace")]
    pub(crate) async fn record_worker_metrics(
        &self,
        state: &LinkState,
        instance: &InstanceId,
        worker: &str,
        batch: Batch,
    ) -> Receipt {
        if batch.sequence == 0 || batch.age_ms >= 300_000 || batch.otlp.len() > MAX_BATCH_BYTES {
            return Receipt::Rejected;
        }
        let Some(Serves::Workspace { id, project }) = state.serves() else { return Receipt::Retry };
        loop {
            let taken = state.metrics.lock().try_take(Instant::now().into_std(), batch.otlp.len());
            let Err(delay) = taken else { break };
            tokio::time::sleep(delay).await;
        }
        // A replay can precede chat recovery or outlive a run. Match the run to a chat only at read time.
        let Some(points) = Readings::from_otlp(&batch.otlp) else { return Receipt::Rejected };
        let input = Collection {
            source: worker.into(),
            location: Some(Location { instance: instance.clone(), workspace: id.clone(), project: project.clone() }),
            sequence: batch.sequence,
            dropped: batch.dropped,
            received_ms: self.now_ms(),
            age_ms: batch.age_ms.cast_signed(),
            points,
        };
        if self.telemetry.record(input).await { Receipt::Committed } else { Receipt::Retry }
    }
}

#[tokio::test]
async fn a_worker_can_replay_every_run_before_the_hub_has_restored_its_chats() {
    use hub_telemetry::Target;
    use hub_telemetry::testing::memory_batch;
    use protocol::model::RunId;

    use crate::hub::tests::hub_in;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let state = LinkState::default();
    let batch = || Batch { sequence: 1, age_ms: 8000, dropped: None, otlp: memory_batch().into() };

    let before = hub.record_worker_metrics(&state, &"i".into(), "worker", batch()).await;
    state.identify(Serves::Workspace { id: "w".into(), project: "p".into() }, "build".into());
    let after = hub.record_worker_metrics(&state, &"i".into(), "worker", batch()).await;

    assert_eq!((before, after), (Receipt::Retry, Receipt::Committed));
    for (run, expected) in [(7, 100), (8, 200)] {
        let target =
            Target { worker: "worker".into(), instance: "i".into(), workspace: "w".into(), run: Some(RunId::new(run)) };
        assert_eq!(hub.telemetry.latest(target).await.unwrap().resident_bytes, Some(expected));
    }
}
