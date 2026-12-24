//! One press, one desk. Choose independently whether a gap or a repeated position matters.

use std::future::ready;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rrpc::{Context, Error, EventFeed, Result};
use rrpc_runtime::{Limits, Publishers};

use super::transport::local;

// The desk reads a small in-memory backlog on connection.
const WAIT: Duration = Duration::from_secs(3);

// Each stream has room for one of these short events, including its source and position.
const ONE_SAMPLE: usize = 104;

#[rrpc::service]
trait Sensors {
    #[subscription(processing = at_least_once)]
    fn meter() -> Events<u64, u64>;

    #[subscription(processing = at_most_once)]
    fn chimes() -> Events<String, u64>;

    #[subscription(processing = best_effort)]
    fn traces() -> Events<String, u64>;
}

#[rrpc::protocol(subscription_open_timeout = WAIT, subscription_read_timeout = WAIT)]
trait Console: Sensors {}

struct Press(Publishers);

impl Sensors for Press {
    fn meter(&self, cx: Context) -> impl Future<Output = Result<EventFeed<u64, u64>>> {
        ready(self.0.open(SensorsService::meter(), &cx))
    }

    fn chimes(&self, cx: Context) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        ready(self.0.open(SensorsService::chimes(), &cx))
    }

    fn traces(&self, cx: Context) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        ready(self.0.open(SensorsService::traces(), &cx))
    }
}

#[tokio::test]
async fn a_full_meter_stream_refuses_the_next_reading_until_the_desk_acknowledges() {
    let rpc = Publishers::new(ONE_SAMPLE, Limits::default());
    rpc.publish(SensorsService::meter(), 42).unwrap();
    assert_eq!(rpc.publish(SensorsService::meter(), 43), Err(Error::Overloaded));

    let session = local(Console::server(Press(rpc.clone())));
    let api = SensorsClient::new(session.client());
    let copies = Arc::new(AtomicU64::new(0));
    let reading = copies.clone();
    let _meter = api
        .meter()
        .process_with(move |event| {
            // The press reports a lifetime total, so repeating a reading is harmless.
            reading.fetch_max(event.value, Ordering::Relaxed);
            ready(Ok(()))
        })
        .watch()
        .await
        .unwrap();
    waiting::task::for_signal("meter flush", rpc.flush()).await.unwrap();
    assert_eq!(copies.load(Ordering::Relaxed), 42);
    rpc.publish(SensorsService::meter(), 43).unwrap();
}

#[tokio::test]
async fn a_full_stream_evicts_the_oldest_chime_or_diagnostic() {
    let rpc = Publishers::new(ONE_SAMPLE, Limits::default());
    for text in ["Cover", "Insert"] {
        rpc.publish(SensorsService::chimes(), text.into()).unwrap();
        rpc.publish(SensorsService::traces(), text.into()).unwrap();
    }

    let session = local(Console::server(Press(rpc)));
    let api = SensorsClient::new(session.client());
    for history in [api.chimes().snapshot().await.unwrap(), api.traces().snapshot().await.unwrap()] {
        assert_eq!(history.after.through, 1);
        assert_eq!(history.events.len(), 1);
        assert_eq!(history.events[0].value, "Insert");
    }
}
