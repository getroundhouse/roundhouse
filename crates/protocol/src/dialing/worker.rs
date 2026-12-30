use crate::worker::RETIRES;
use crate::worker::v8::WorkerV8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerProtocol {
    V8,
    /// Goes at worker protocol 9. Only ticket admission so the provider can end this worker.
    V7,
}

impl WorkerProtocol {
    pub const OFFERED: &'static [&'static [u8]] = match RETIRES {
        Some(7) => &[Self::V8.alpn(), Self::V7.alpn()],
        None => &[Self::V8.alpn()],
        Some(_) => panic!("the retiring worker needs its exact protocol identifier"),
    };

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V8 => WorkerV8::ALPN,
            Self::V7 => b"roundhouse/worker/7/rrpc/2",
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        if alpn == Self::V8.alpn() {
            Some(Self::V8)
        } else if RETIRES == Some(7) && alpn == Self::V7.alpn() {
            Some(Self::V7)
        } else {
            None
        }
    }
}
