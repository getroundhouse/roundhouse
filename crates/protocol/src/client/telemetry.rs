use rrpc::minicbor::bytes::ByteVec;

use crate::client_to_hub::RPC_TIMEOUT;
use crate::telemetry::BatchRate;
pub use crate::telemetry::Receipt;

/// Clients can replay a saved batch across app launches for one day.
pub const KEEP_MS: i64 = 86_400_000;

#[rrpc::service]
pub trait Telemetry {
    /// After a timeout or disconnect, retry with the same producer, signal and sequence.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn submit(batch: Batch) -> Command<Receipt>;
}

#[rrpc::message]
#[derive(Clone)]
pub struct Batch {
    /// UUID of the app process that recorded these observations, including on replay.
    #[n(1)]
    pub producer: String,
    /// Starts at one for each producer, destination and signal.
    #[n(2)]
    pub sequence: u64,
    #[n(3)]
    pub age_ms: u64,
    #[n(4)]
    pub signal: Signal,
    #[n(5)]
    pub otlp: ByteVec,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Signal {
    #[n(1)]
    Logs,
    #[n(2)]
    Metrics,
    #[n(3)]
    Traces,
}

impl Signal {
    pub fn rate(self) -> BatchRate {
        match self {
            Self::Logs => BatchRate::logs(),
            Self::Metrics | Self::Traces => BatchRate::default(),
        }
    }
}
