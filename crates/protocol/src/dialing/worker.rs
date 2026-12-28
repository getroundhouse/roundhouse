use super::WORKER_ALPN;
use crate::worker::v7::WorkerV7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerProtocol {
    /// Binary rRPC worker connection.
    V7,
    /// Goes at worker protocol 8. The hub recognizes Worker 6 connections so the provider can end those workers.
    Legacy,
}

impl WorkerProtocol {
    const SUPPORTED: &'static [Self] = &[Self::V7, Self::Legacy];

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V7 => WorkerV7::ALPN,
            Self::Legacy => WORKER_ALPN,
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        Self::SUPPORTED.iter().copied().find(|protocol| protocol.alpn() == alpn)
    }
}
