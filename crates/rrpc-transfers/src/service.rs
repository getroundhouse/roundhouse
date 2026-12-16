use std::time::Duration;

use crate::{Digest, Identity};

pub const MAX_CHUNK: u32 = 4 * 1024 * 1024;

#[rrpc::message]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    #[n(1)]
    Expired,
    #[n(2)]
    SourceUnavailable,
    #[n(3)]
    IntegrityMismatch,
    #[n(4)]
    StorageUnavailable,
    #[n(5)]
    TooLarge,
    #[n(6)]
    InvalidRange,
    #[n(7)]
    Cancelled,
}

#[rrpc::message]
#[derive(Debug, Clone)]
pub struct Range {
    #[n(1)]
    pub object: Identity,
    #[n(2)]
    pub start: u64,
    #[n(3)]
    pub length: u32,
}

#[rrpc::message]
#[derive(Debug, Clone)]
pub struct Chunk {
    #[n(1)]
    pub start: u64,
    #[n(2)]
    #[cbor(with = "rrpc::minicbor::bytes")]
    pub bytes: Vec<u8>,
    #[n(3)]
    pub checksum: Digest,
}

#[rrpc::message]
#[must_use]
pub enum Part {
    #[n(1)]
    Data(#[n(1)] Identity, #[n(2)] Chunk),
    #[n(2)]
    End,
    #[n(3)]
    Failed(#[n(1)] Failure),
}

#[rrpc::message]
#[derive(Clone)]
pub struct Upload {
    #[n(1)]
    pub target: Identity,
    #[n(2)]
    pub chunk: Chunk,
}

#[rrpc::message]
#[must_use]
pub enum Receipt {
    #[n(1)]
    Through(#[n(1)] u64),
    #[n(2)]
    Complete(#[n(1)] Identity),
    #[n(3)]
    Failed(#[n(1)] Failure),
}

// Interactive seeks stay short. One upload chunk may include a durable flush.
const SEEK: Duration = Duration::from_secs(5);
const STAGE: Duration = Duration::from_secs(15);

#[rrpc::service]
pub trait Transfers {
    #[rpc(timeout=SEEK,retry=safe)]
    fn read_range(range: Range) -> Query<Part>;

    #[rpc(timeout=STAGE,retry=safe)]
    fn checksum(object: Identity) -> Query<Result<Digest, Failure>>;

    #[rpc(timeout=STAGE,retry=safe)]
    fn stage(request: Upload) -> Command<Receipt>;
}
