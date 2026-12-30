//! Unsent OTLP only. The same queue and sequence numbers survive hub redials.

use std::collections::VecDeque;
use std::sync::{Arc, Once};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::telemetry::{BatchRate, MAX_BATCH_BYTES};
use protocol::worker::metrics::{Batch, Dropped, MetricsClient, Receipt};
use tokio::sync::Notify;
use tokio::time::Instant;

const KEEP: Duration = Duration::from_mins(5);
const CAPACITY: usize = 5 * 1024 * 1024;

#[derive(Default)]
pub struct Metrics {
    started: Once,
    pending: Mutex<Pending>,
    ready: Notify,
}

#[derive(Default)]
struct Pending {
    sequence: u64,
    bytes: usize,
    unsent: VecDeque<Queued>,
    loss: Option<Loss>,
    rate: BatchRate,
}

struct Queued {
    at: Instant,
    sequence: u64,
    bytes: Vec<u8>,
}

struct Loss {
    first: Instant,
    last: Instant,
    counts: Dropped,
}

#[derive(Clone, Copy)]
enum Discard {
    Expired,
    Evicted,
    Rejected,
}

impl Metrics {
    pub(crate) fn start(&self, observe: impl FnOnce()) {
        self.started.call_once(observe);
    }

    /// Called on the SDK thread, including during disconnections.
    pub fn enqueue(&self, bytes: Vec<u8>) {
        if bytes.is_empty() || bytes.len() > MAX_BATCH_BYTES {
            return;
        }
        let mut pending = self.pending.lock();
        pending.sequence += 1;
        let now = Instant::now();
        let batch = Queued { at: now, sequence: pending.sequence, bytes };
        pending.bytes += batch.bytes.len();
        pending.unsent.push_back(batch);
        pending.prune(now);
        drop(pending);
        self.ready.notify_one();
    }

    /// The connection owns this task. Cancellation leaves the front item available to the next connection.
    #[expect(clippy::disallowed_methods, reason = "pace retries and replay of telemetry")]
    pub(crate) async fn deliver(self: Arc<Self>, hub: MetricsClient) {
        loop {
            let next = self.pending.lock().next(Instant::now());
            let batch = match next {
                Ok(Some(batch)) => batch,
                Ok(None) => {
                    self.ready.notified().await;
                    continue;
                }
                Err(wait) => {
                    tokio::time::sleep(wait).await;
                    continue;
                }
            };
            let sequence = batch.sequence;
            match hub.record(batch).await {
                Ok(Receipt::Committed) => self.pending.lock().remove(sequence, None),
                Ok(Receipt::Rejected) => self.pending.lock().remove(sequence, Some(Discard::Rejected)),
                Ok(Receipt::Retry) | Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
            }
        }
    }
}

impl Pending {
    fn prune(&mut self, now: Instant) {
        while let Some(batch) = self.unsent.front() {
            let why = if now.duration_since(batch.at) >= KEEP {
                Discard::Expired
            } else if self.bytes > CAPACITY {
                Discard::Evicted
            } else {
                break;
            };
            self.remove(batch.sequence, Some(why));
        }
    }

    fn remove(&mut self, sequence: u64, discard: Option<Discard>) {
        // An in-flight item can expire before the receipt arrives.
        let Some(batch) = self.unsent.pop_front_if(|b| b.sequence == sequence) else { return };
        self.bytes -= batch.bytes.len();
        let Some(why) = discard else {
            self.loss = None;
            return;
        };
        let loss = self.loss.get_or_insert(Loss { first: batch.at, last: batch.at, counts: Dropped::default() });
        loss.last = batch.at;
        loss.counts.bytes += u64::try_from(batch.bytes.len()).unwrap_or_default();
        match why {
            Discard::Expired => loss.counts.expired += 1,
            Discard::Evicted => loss.counts.evicted += 1,
            Discard::Rejected => loss.counts.rejected += 1,
        }
    }

    fn next(&mut self, now: Instant) -> Result<Option<Batch>, Duration> {
        self.prune(now);
        let Some(batch) = self.unsent.front() else { return Ok(None) };
        self.rate.try_take(now.into_std(), batch.bytes.len())?;
        let age = |at| u64::try_from(now.duration_since(at).as_millis()).unwrap_or(u64::MAX);
        let dropped = self.loss.as_ref().map(|loss| Dropped {
            oldest_age_ms: age(loss.first),
            newest_age_ms: age(loss.last),
            ..loss.counts
        });
        Ok(Some(Batch { sequence: batch.sequence, age_ms: age(batch.at), otlp: batch.bytes.clone().into(), dropped }))
    }
}

#[cfg(test)]
mod tests {
    use protocol::worker::metrics::{Metrics as Serves, MetricsService as ServesService};
    use protocol::worker::v8::WorkerV8;
    use rrpc::{Context, HandlerResult};
    use tokio::sync::mpsc;

    use super::*;

    #[rrpc::protocol(profile = WorkerV8, caller = rrpc::Side::Initiator)]
    trait Hub: Serves {}

    /// Whether it answers too.
    struct Recording(mpsc::UnboundedSender<(u64, Vec<u8>)>, bool);

    impl Serves for Recording {
        async fn record(&self, cx: Context, batch: Batch) -> HandlerResult<Receipt> {
            self.0.send((batch.sequence, batch.otlp.into())).unwrap();
            cx.reply(if self.1 { Receipt::Committed } else { std::future::pending().await })
        }
    }

    #[tokio::test]
    async fn a_batch_whose_hub_goes_before_it_answers_is_sent_to_the_next_and_once_kept_never_again() {
        let (queue, (heard, mut sent)) = (Arc::new(Metrics::default()), mpsc::unbounded_channel());
        let hub = |answers| test_worker::Loopback::to(Hub::server(Recording(heard.clone(), answers)));
        let deliver = |hub: &test_worker::Loopback| {
            let mut connection = tokio::task::JoinSet::new();
            connection.spawn(queue.clone().deliver(MetricsClient::new(hub.client())));
            connection
        };
        queue.enqueue(vec![1]);

        let going = hub(false);
        let delivering = deliver(&going);
        assert_eq!(waiting::task::for_signal("the batch", sent.recv()).await, Some((1, vec![1])));
        drop((going, delivering));
        let next = hub(true);
        let _delivering = deliver(&next);
        assert_eq!(waiting::task::for_signal("the batch again", sent.recv()).await, Some((1, vec![1])));
        queue.enqueue(vec![2]);

        assert_eq!(waiting::task::for_signal("only the next batch", sent.recv()).await, Some((2, vec![2])));
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_without_a_receipt_replays_the_same_sequence_and_expiry_cannot_remove_its_successor() {
        let queue = Metrics::default();
        queue.enqueue(vec![1]);
        let first = Instant::now();
        let sent = queue.pending.lock().next(first).unwrap().unwrap();
        assert_eq!(sent.sequence, 1);
        tokio::time::advance(Duration::from_secs(1)).await;
        queue.enqueue(vec![2]);
        let mut pending = queue.pending.lock();
        let retry = pending.next(Instant::now()).unwrap().unwrap();
        assert_eq!((retry.sequence, retry.age_ms), (1, 1000));
        assert_eq!(retry.otlp, sent.otlp);
        let successor = pending.next(first + KEEP).unwrap().unwrap();
        assert_eq!(successor.sequence, 2);
        pending.remove(1, None);
        assert_eq!(pending.next(first + KEEP).unwrap().unwrap().sequence, 2);
        let loss = successor.dropped.unwrap();
        assert_eq!(
            loss,
            Dropped { expired: 1, bytes: 1, oldest_age_ms: 300_000, newest_age_ms: 300_000, ..Dropped::default() }
        );
        pending.remove(2, None);
        assert!(pending.loss.is_none());
        assert_eq!(pending.bytes, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_queue_keeps_sending_when_arrivals_evict_the_front_during_every_wait() {
        let queue = Metrics::default();
        let size = 32 * 1024;
        queue.enqueue(vec![0; MAX_BATCH_BYTES]);
        let burst = queue.pending.lock().next(Instant::now()).unwrap().unwrap();
        queue.pending.lock().remove(burst.sequence, None);
        for _ in 0..CAPACITY / size {
            queue.enqueue(vec![1; size]);
        }

        for (sequence, evicted) in [(4, 2), (6, 1), (8, 1)] {
            assert_eq!(queue.pending.lock().next(Instant::now()).err(), Some(Duration::from_secs(2)));
            for _ in 0..2 {
                tokio::time::advance(Duration::from_secs(1)).await;
                queue.enqueue(vec![1; size]);
            }
            let batch = queue.pending.lock().next(Instant::now()).unwrap().unwrap();
            assert_eq!((batch.sequence, batch.dropped.unwrap().evicted), (sequence, evicted));
            queue.pending.lock().remove(batch.sequence, None);
        }
    }

    #[test]
    fn the_oldest_batches_make_room_and_leave_a_sequence_gap() {
        let queue = Metrics::default();
        for _ in 0..=CAPACITY / MAX_BATCH_BYTES {
            queue.enqueue(vec![0; MAX_BATCH_BYTES]);
        }
        let mut pending = queue.pending.lock();
        assert_eq!(pending.bytes, CAPACITY);
        let now = Instant::now();
        assert_eq!(pending.next(now).unwrap().unwrap().sequence, 2);
        pending.remove(2, Some(Discard::Rejected));
        let batch = pending.next(now + Duration::from_secs(4)).unwrap().unwrap();
        let loss = batch.dropped.unwrap();
        assert_eq!((loss.evicted, loss.rejected, loss.bytes), (1, 1, 131_072));
    }
}
