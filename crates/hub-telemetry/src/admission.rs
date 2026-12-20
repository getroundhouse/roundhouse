use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use protocol::client::telemetry::{Batch, KEEP_MS, Receipt, Signal};
use protocol::model::DeviceId;
use protocol::telemetry::{BatchRate, MAX_BATCH_BYTES};
use uuid::{Uuid, Variant};

// The SDK can split and validate batches without depending on the protocol.
const _: () = assert!(telemetry_sdk::MAX_BATCH_BYTES == MAX_BATCH_BYTES);

/// One pending write per device and signal. Charge the device across reconnects
/// and app launches so a new producer ID cannot buy another burst.
#[derive(Default)]
pub(super) struct Admission {
    devices: HashMap<(DeviceId, Signal), Sender>,
    retries: u64,
    rejected: u64,
    reported: Option<Instant>,
}

struct Sender {
    rate: BatchRate,
    seen: Instant,
    pending: Weak<()>,
}

pub(super) const PER_SIGNAL: usize = 8;

impl Admission {
    /// A full queue must not itself generate an unbounded stream of events.
    pub(super) fn observe(&mut self, receipt: &Receipt) -> Option<(u64, u64)> {
        match receipt {
            Receipt::Retry => self.retries = self.retries.saturating_add(1),
            Receipt::Rejected => self.rejected = self.rejected.saturating_add(1),
            Receipt::Committed => {}
        }
        if (self.retries == 0 && self.rejected == 0)
            || self.reported.is_some_and(|last| last.elapsed() < Duration::from_mins(1))
        {
            return None;
        }
        self.reported = Some(Instant::now());
        Some((std::mem::take(&mut self.retries), std::mem::take(&mut self.rejected)))
    }

    pub(super) fn accept(&mut self, device: &DeviceId, batch: &Batch, now: Instant) -> Result<Arc<()>, Receipt> {
        if batch.sequence == 0
            || batch.age_ms >= KEEP_MS.unsigned_abs()
            || batch.otlp.is_empty()
            || batch.otlp.len() > MAX_BATCH_BYTES
            || !valid_producer(&batch.producer)
        {
            return Err(Receipt::Rejected);
        }
        self.devices.retain(|_, sender| {
            sender.pending.strong_count() > 0 || now.duration_since(sender.seen) < Duration::from_secs(4)
        });
        let busy = self
            .devices
            .iter()
            .filter(|((_, signal), sender)| *signal == batch.signal && sender.pending.strong_count() > 0)
            .count();
        if busy >= PER_SIGNAL {
            return Err(Receipt::Retry);
        }
        let sender = self.devices.entry((device.clone(), batch.signal)).or_insert_with(|| Sender {
            rate: batch.signal.rate(),
            seen: now,
            pending: Weak::new(),
        });
        if sender.pending.strong_count() > 0 || sender.rate.try_take(now, batch.otlp.len()).is_err() {
            return Err(Receipt::Retry);
        }
        let permit = Arc::new(());
        sender.seen = now;
        sender.pending = Arc::downgrade(&permit);
        Ok(permit)
    }
}

fn valid_producer(value: &str) -> bool {
    value.len() == 36
        && Uuid::try_parse(value).is_ok_and(|id| {
            id.get_version_num() == 4 && id.get_variant() == Variant::RFC4122 && id.to_string() == value
        })
}
