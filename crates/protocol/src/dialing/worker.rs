use serde::{Deserialize, Serialize};

use super::WORKER_ALPN;
use crate::worker::v7::WorkerV7;

/// Goes at worker protocol 8. Selects which protocol a dialing worker negotiates while workspaces still use JSON.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkerProtocol {
    /// Binary rRPC worker connection.
    V7,
    /// Goes at worker protocol 8. Workspace workers still dial JSON until they move to Worker 7.
    #[default]
    Legacy,
}

impl WorkerProtocol {
    pub const SUPPORTED: &'static [Self] = &[Self::V7, Self::Legacy];

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V7 => WorkerV7::ALPN,
            Self::Legacy => WORKER_ALPN,
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        Self::SUPPORTED.iter().copied().find(|protocol| protocol.alpn() == alpn)
    }

    pub fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }
}
