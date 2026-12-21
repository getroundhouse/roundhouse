use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use client_core::Hub;
use parking_lot::Mutex;
use protocol::client::telemetry::Signal;
use protocol::model::HubKey;
use protocol::telemetry::MAX_BATCH_BYTES;
use telemetry_sdk::client::{self, Exporter};

use super::queue::Queue;
use super::replay::Replay;

// At most 2 MiB of encoded batches can wait on a slow disk.
const WRITES: usize = 32;

#[derive(Clone)]
pub struct Delivery {
    inbox: Arc<Mutex<Inbox>>,
    exporter: Exporter,
}

#[derive(Default)]
struct Inbox {
    writer: Option<Writer>,
    paired: BTreeMap<HubKey, i64>,
    next: i64,
    streams: HashMap<(HubKey, Signal), Stream>,
}

struct Writer {
    send: flume::Sender<Message>,
    stopped: flume::Receiver<()>,
}

#[derive(Default)]
struct Stream {
    sequence: u64,
    overflow: Overflow,
}

#[derive(Default)]
pub(super) struct Overflow {
    pub count: u64,
    pub bytes: usize,
}

pub(super) struct Target {
    pub hub: HubKey,
    pub sequence: u64,
    pub overflow: Overflow,
}

pub(super) enum Message {
    Save(Vec<Target>, Signal, Vec<u8>, i64),
    Paired(HashSet<HubKey>),
    Attach(HubKey, Hub),
    Flush(flume::Sender<()>),
}

impl Delivery {
    /// Install the exporter before opening the queue so startup errors reach the private log.
    pub fn new(service: client::Service, paired: Vec<HubKey>) -> Self {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let device = inbox.clone();
        let queue = inbox.clone();
        let exporter = Exporter::new(
            service,
            &client_signals::SIGNALS,
            move || device.lock().paired.values().copied().collect(),
            move |ids, signal, bytes| {
                let signal = match signal {
                    client::Signal::Logs => Signal::Logs,
                    client::Signal::Metrics => Signal::Metrics,
                    client::Signal::Traces => Signal::Traces,
                };
                queue.lock().enqueue(ids, signal, bytes);
            },
        );
        let delivery = Self { inbox, exporter };
        delivery.set_paired(paired);
        delivery
    }

    pub fn exporter(&self) -> Exporter {
        self.exporter.clone()
    }

    /// Scope synchronous work to this pairing. A forgotten or unknown hub stays
    /// unavailable to that work even if the user pairs it again.
    pub fn for_hub(&self, key: &HubKey) -> impl Drop + use<> {
        client::for_destination(self.inbox.lock().paired.get(key).copied())
    }

    /// Start once per process in a private directory excluded from backups.
    pub fn start(&self, directory: PathBuf) {
        let mut inbox = self.inbox.lock();
        if inbox.writer.is_some() {
            return;
        }
        let (send, receive) = flume::unbounded();
        let (running, stopped) = flume::bounded(0);
        let _ = send.send(Message::Paired(inbox.paired.keys().cloned().collect()));
        inbox.writer = Some(Writer { send, stopped });
        drop(inbox);
        let started = std::thread::Builder::new().name("telemetry-queue".into()).spawn(move || {
            let _running = running;
            if let Err(error) = Queue::open(&directory).and_then(|queue| Replay::run(queue, &receive)) {
                tracing::error!(name: "telemetry.queue_failed", %error, "Telemetry storage stopped");
            }
        });
        if let Err(error) = started {
            tracing::error!(name: "telemetry.start_failed", %error, "Could not start telemetry storage");
        }
    }

    pub fn set_paired(&self, hubs: Vec<HubKey>) {
        let mut inbox = self.inbox.lock();
        let paired: HashSet<_> = hubs.into_iter().collect();
        // Re-pairing during this launch must never reuse a committed sequence.
        for ((hub, _), stream) in &mut inbox.streams {
            if !paired.contains(hub) {
                stream.overflow = Overflow::default();
            }
        }
        // An ID identifies one continuous pairing, including across reconnects.
        let Inbox { paired: current, next, .. } = &mut *inbox;
        current.retain(|hub, _| paired.contains(hub));
        for hub in &paired {
            current.entry(hub.clone()).or_insert_with(|| {
                *next += 1;
                *next
            });
        }
        if let Some(writer) = &inbox.writer {
            let _ = writer.send.send(Message::Paired(paired));
        }
    }

    pub fn attach(&self, key: HubKey, hub: Hub) {
        let inbox = self.inbox.lock();
        if inbox.paired.contains_key(&key)
            && let Some(writer) = &inbox.writer
        {
            let _ = writer.send.send(Message::Attach(key, hub));
        }
    }

    /// Collect the last interval of metrics and wait for disk writes on a background thread.
    pub fn flush(&self) {
        self.exporter.flush();
        let (send, done) = flume::bounded(1);
        let inbox = self.inbox.lock();
        let Some(writer) = &inbox.writer else { return };
        let stopped = writer.stopped.clone();
        let _ = writer.send.send(Message::Flush(send));
        drop(inbox);
        // The inbox can still hold the acknowledgement sender after a failed write.
        flume::Selector::new().recv(&done, |_| ()).recv(&stopped, |_| ()).wait();
    }

    #[cfg(feature = "testing")]
    pub fn has_writer(&self) -> bool {
        self.inbox.lock().writer.is_some()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn enqueue(&self, hubs: &[&HubKey], signal: Signal, bytes: Vec<u8>) {
        let mut inbox = self.inbox.lock();
        let ids: Vec<_> = hubs.iter().filter_map(|hub| inbox.paired.get(*hub).copied()).collect();
        inbox.enqueue(&ids, signal, bytes);
    }
}

impl Inbox {
    fn enqueue(&mut self, ids: &[i64], signal: Signal, bytes: Vec<u8>) {
        let Some(writer) = &self.writer else { return };
        let at = now_ms();
        let full = writer.send.len() >= WRITES || !(1..=MAX_BATCH_BYTES).contains(&bytes.len());
        let mut targets = Vec::new();
        for (hub, id) in &self.paired {
            if !ids.contains(id) {
                continue;
            }
            let stream = self.streams.entry((hub.clone(), signal)).or_default();
            stream.sequence += 1;
            if full {
                stream.overflow.count += 1;
                stream.overflow.bytes += bytes.len();
            } else {
                targets.push(Target {
                    hub: hub.clone(),
                    sequence: stream.sequence,
                    overflow: std::mem::take(&mut stream.overflow),
                });
            }
        }
        if !targets.is_empty() {
            let _ = writer.send.send(Message::Save(targets, signal, bytes, at));
        }
    }
}

pub(super) fn now_ms() -> i64 {
    let elapsed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}
