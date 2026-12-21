use protocol::client::telemetry::{KEEP_MS, Receipt, Signal};
use protocol::model::HubKey;
use protocol::telemetry::MAX_BATCH_BYTES;
use telemetry_sdk::client::Service;

use super::Delivery;
use super::delivery::{Overflow, Target, now_ms};
use super::queue::Queue;

fn target(key: &str, sequence: u64) -> Target {
    Target { hub: key.into(), sequence, overflow: Overflow::default() }
}

#[test]
fn relaunch_preserves_the_original_identity_and_each_hubs_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let first = HubKey::from("a");
    let second = HubKey::from("b");
    let mut queue = Queue::open(dir.path()).unwrap();
    queue.save(&[target("a", 1), target("b", 1)], Signal::Logs, &[4, 5], 100).unwrap();
    let sent = queue.next(&first, Signal::Logs, 200).unwrap().unwrap();
    assert_eq!(uuid::Uuid::parse_str(&sent.batch.producer).unwrap().get_version_num(), 4);
    queue.acknowledge(&first, sent.id, &Receipt::Committed).unwrap();
    queue.acknowledge(&second, sent.id, &Receipt::Retry).unwrap();
    drop(queue);

    let mut queue = Queue::open(dir.path()).unwrap();
    queue.save(&[target("b", 1)], Signal::Logs, &[6], 300).unwrap();
    assert!(queue.next(&first, Signal::Logs, 400).unwrap().is_none());
    let replay = queue.next(&second, Signal::Logs, 400).unwrap().unwrap();
    assert_eq!(sent.id, replay.id);
    assert_eq!(replay.batch.sequence, 1);
    assert_eq!(replay.batch.producer, sent.batch.producer);
    assert_eq!(replay.batch.age_ms, 300);
    assert_eq!(replay.batch.otlp.as_slice(), &[4, 5]);

    queue.acknowledge(&second, replay.id, &Receipt::Committed).unwrap();
    let fresh = queue.next(&second, Signal::Logs, 401).unwrap().unwrap();
    assert_ne!(fresh.batch.producer, sent.batch.producer);
    assert_eq!(fresh.batch.sequence, 1);
    assert_eq!(fresh.batch.otlp.as_slice(), &[6]);
}

#[test]
fn expiry_removes_a_batch_for_all_hubs_and_rejection_only_for_the_hub_that_replied() {
    let dir = tempfile::tempdir().unwrap();
    let mut queue = Queue::open(dir.path()).unwrap();
    let first = HubKey::from("a");
    let second = HubKey::from("b");
    for i in 1..=4 {
        queue.save(&[target("a", i), target("b", i)], Signal::Metrics, &[1, 2], i64::try_from(i).unwrap()).unwrap();
    }
    let sent = queue.next(&first, Signal::Metrics, 10).unwrap().unwrap();
    queue.acknowledge(&second, sent.id, &Receipt::Committed).unwrap();
    assert_eq!(queue.expire(KEEP_MS).unwrap(), Some(KEEP_MS + 1));
    assert_eq!(queue.expire(KEEP_MS + 1).unwrap(), Some(KEEP_MS + 2));
    queue.acknowledge(&first, sent.id, &Receipt::Committed).unwrap();
    let next = queue.next(&first, Signal::Metrics, KEEP_MS + 1).unwrap().unwrap();
    assert_eq!(next.batch.sequence, 2);
    queue.acknowledge(&first, next.id, &Receipt::Rejected).unwrap();
    drop(queue);

    let mut queue = Queue::open(dir.path()).unwrap();
    let next = queue.next(&first, Signal::Metrics, KEEP_MS + 1).unwrap().unwrap();
    assert_eq!(next.batch.sequence, 3);
    let unaffected = queue.next(&second, Signal::Metrics, KEEP_MS + 1).unwrap().unwrap();
    assert_eq!(unaffected.batch.sequence, 2);

    queue.acknowledge(&first, next.id, &Receipt::Committed).unwrap();
    assert_eq!(queue.next(&first, Signal::Metrics, KEEP_MS + 1).unwrap().unwrap().batch.sequence, 4);
    assert_eq!(queue.expire(KEEP_MS + 4).unwrap(), None);
    for hub in [&first, &second] {
        assert!(queue.next(hub, Signal::Metrics, KEEP_MS + 4).unwrap().is_none());
    }
}

#[test]
fn each_signal_evicts_its_oldest_payload_once_even_with_two_destinations() {
    let mut queue = Queue::initialize(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let full = vec![1; MAX_BATCH_BYTES];
    let first = HubKey::from("a");
    let limits = [(Signal::Logs, 160), (Signal::Metrics, 80), (Signal::Traces, 80)];
    for (signal, limit) in limits {
        for i in 1..=limit {
            queue.save(&[target("a", i), target("b", i)], signal, &full, 50).unwrap();
        }
    }
    for (signal, limit) in limits {
        assert_eq!(queue.next(&first, signal, 60).unwrap().unwrap().batch.sequence, 1);
        queue.save(&[target("a", limit + 1)], signal, &[2], 60).unwrap();
        let next = queue.next(&first, signal, 70).unwrap().unwrap();
        assert_eq!(next.batch.sequence, 2);
        let other = queue.next(&"b".into(), signal, 70).unwrap().unwrap();
        assert_eq!(other.batch.sequence, 2);
    }
}

#[test]
fn flushing_keeps_the_original_destinations_and_purges_work_for_a_forgotten_hub() {
    let dir = tempfile::tempdir().unwrap();
    let a = HubKey::from("a");
    let b = HubKey::from("b");
    let delivery = Delivery::new(Service::DESKTOP, vec![a.clone(), b.clone()]);
    delivery.start(dir.path().into());
    delivery.enqueue(&[&a, &b], Signal::Logs, vec![1]);
    delivery.set_paired(vec![a.clone()]);
    delivery.enqueue(&[&b], Signal::Logs, vec![2]);
    delivery.set_paired(vec![a.clone(), b.clone()]);
    delivery.enqueue(&[&b], Signal::Logs, vec![3]);
    delivery.enqueue(&[&a], Signal::Traces, vec![0; MAX_BATCH_BYTES + 1]);
    delivery.enqueue(&[&a, &a], Signal::Traces, vec![4]);
    delivery.flush();

    let queue = Queue::open(dir.path()).unwrap();
    let next = |key, signal| queue.next(key, signal, now_ms()).unwrap().unwrap().batch;
    assert_eq!(next(&a, Signal::Logs).otlp.as_slice(), &[1]);
    assert_eq!(next(&b, Signal::Logs).otlp.as_slice(), &[3]);
    assert_eq!(next(&b, Signal::Logs).sequence, 2);
    let trace = next(&a, Signal::Traces);
    assert_eq!(trace.sequence, 2);
    assert_eq!(trace.otlp.as_slice(), &[4]);
    assert!(queue.next(&b, Signal::Traces, now_ms()).unwrap().is_none());
}

#[test]
fn a_directory_that_cannot_open_does_not_hold_up_flush() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let delivery = Delivery::new(Service::DESKTOP, vec!["hub".into()]);
    delivery.start(file.path().into());
    delivery.enqueue(&[&"hub".into()], Signal::Logs, vec![1]);
    delivery.flush();
    delivery.flush();
}

struct Device(&'static str);

impl client_core::Ends for Device {
    fn end(&self) {}

    fn hub_key(&self) -> Option<String> {
        Some(self.0.into())
    }

    fn client_key(&self) -> Option<String> {
        Some("device".into())
    }

    fn on_this_machine(&self) -> bool {
        false
    }
}

enum Reply {
    Unsupported,
    Pending,
    Committed,
}

struct Link(Reply, flume::Sender<()>);

impl rrpc::Link for Link {
    fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Telemetry.submit");
        let deadline = std::time::Instant::now() + request.method.timeout.unwrap();
        self.1.send(()).unwrap();
        match self.0 {
            Reply::Unsupported => Err(rrpc::Error::Unsupported),
            Reply::Pending => Ok(rrpc::Pending::new(deadline, Box::pin(std::future::pending()))),
            Reply::Committed => Ok(rrpc::Pending::new(deadline, Box::pin(async { rrpc::encode(Receipt::Committed) }))),
        }
    }

    fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
        panic!("unexpected subscription")
    }
}

fn connect(key: &'static str, reply: Reply) -> (client_core::Connection, flume::Receiver<()>) {
    use std::task::{Context, Waker};
    let (send, receive) = flume::unbounded();
    let client = protocol::client::v7::ClientToHub::client(Link(reply, send));
    let (connection, _) = client_core::Connection::application_with_scheduler(client, None, Device(key), |mut work| {
        // Each simulated response is ready immediately or stays pending until disconnection.
        let _ = work.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        Ok(Box::new(parking_lot::Mutex::new(work)))
    })
    .unwrap();
    (connection, receive)
}

#[test]
fn a_hub_cannot_receive_a_batch_intended_for_another_hub() {
    use protocol::client::telemetry::{Batch, TelemetryClient};

    let (connection, received) = connect("other", Reply::Committed);
    let batch = Batch {
        producer: uuid::Uuid::new_v4().to_string(),
        sequence: 1,
        age_ms: 0,
        signal: Signal::Logs,
        otlp: vec![1].into(),
    };
    let scheduled = connection.schedule_call(&"intended".into(), |client| TelemetryClient::new(client).submit(batch));
    assert!(matches!(scheduled, Err(rrpc::Error::Unauthorized)));
    assert!(received.is_empty());
}

#[test]
fn a_stalled_or_older_hub_replays_on_reconnect_without_delaying_another_hub_or_flush() {
    for reply in [Reply::Pending, Reply::Unsupported] {
        let dir = tempfile::tempdir().unwrap();
        let a = HubKey::from("a");
        let b = HubKey::from("b");
        let delivery = Delivery::new(Service::DESKTOP, vec![a.clone(), b.clone()]);
        delivery.start(dir.path().into());
        let (slow, held) = connect("a", reply);
        let hub = client_core::Hub::caught_up_on(&slow);
        delivery.attach(a.clone(), hub.clone());
        let (fast, received) = connect("b", Reply::Committed);
        delivery.attach(b.clone(), client_core::Hub::caught_up_on(&fast));

        for i in 1..=2 {
            delivery.enqueue(&[&a, &b], Signal::Traces, vec![i]);
        }
        delivery.flush();
        held.recv_timeout(waiting::LIMIT).expect("slow hub batch");
        received.recv_timeout(waiting::LIMIT).expect("fast hub first batch");
        received.recv_timeout(waiting::LIMIT).expect("fast hub second batch");
        assert!(held.is_empty());

        let (replacement, replayed) = connect("a", Reply::Committed);
        hub.carry_on_to(&replacement);
        replayed.recv_timeout(waiting::LIMIT).expect("replayed first batch");
        replayed.recv_timeout(waiting::LIMIT).expect("replayed second batch");
        assert!(received.is_empty());
    }
}
