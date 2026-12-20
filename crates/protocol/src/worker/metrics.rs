//! After a hub offers metrics in Hello, the worker can open one bidirectional
//! iroh stream per batch. The admitted connection identifies the producer.

use rrpc::minicbor::bytes::ByteVec;

/// Allow a small rRPC envelope around the 64 KiB OTLP payload.
pub const MAX_FRAME: usize = 64 * 1024 + 128;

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

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum Receipt {
    /// The batch is durable, including when an earlier reply was lost.
    #[n(1)]
    Committed,
    /// Keep the batch while the store or a run is unavailable.
    #[n(2)]
    Retry,
    /// Invalid data cannot become usable on a retry.
    #[n(3)]
    Rejected,
}
