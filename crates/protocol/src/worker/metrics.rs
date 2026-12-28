//! The admitted connection identifies the producer.

use std::time::Duration;

use rrpc::minicbor::bytes::ByteVec;

pub use crate::telemetry::Receipt;

/// A slow store shouldn't hold a call for the life of the queue.
pub const RECORDED_WITHIN: Duration = Duration::from_secs(10);

#[rrpc::service]
pub trait Metrics {
    /// Sending a batch again is safe, since its sequence says whether the hub has it. Send one at a time.
    #[rpc(timeout = RECORDED_WITHIN)]
    fn record(batch: Batch) -> Command<Receipt>;
}

#[rrpc::message]
#[derive(Clone)]
pub struct Batch {
    /// Starts at one and survives reconnects to the same worker.
    #[n(1)]
    pub sequence: u64,
    /// Monotonic age at send time, independent of differences in wall clocks.
    #[n(2)]
    pub age_ms: u64,
    #[n(3)]
    pub otlp: ByteVec,
    #[n(4)]
    pub dropped: Option<Dropped>,
}

/// One bounded report about the unsent batches preceding a delivery.
/// Ages are measured with the same monotonic clock as the batch.
#[rrpc::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    #[n(1)]
    pub expired: u64,
    #[n(2)]
    pub evicted: u64,
    #[n(3)]
    pub rejected: u64,
    #[n(4)]
    pub bytes: u64,
    #[n(5)]
    pub oldest_age_ms: u64,
    #[n(6)]
    pub newest_age_ms: u64,
}
