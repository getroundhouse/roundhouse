use rrpc::Profile;

use super::CLIENT_ALPN;
use crate::client::admin_v1::RecoveryV1;

/// The hub selects the first protocol it shares with the client. Keep every admin version available
/// across application breaks so an older client can still inspect and restart a newer hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientProtocol {
    /// The existing v6 wire, including its hello for the device name and optional features.
    V6,
    Admin1,
    /// Unversioned hubs and clients negotiate the application version in hello.
    Legacy,
}

impl ClientProtocol {
    pub const ADMIN: &'static [Self] = &[Self::Admin1, Self::Legacy];
    pub const SUPPORTED: &'static [Self] = &[Self::V6, Self::Admin1, Self::Legacy];

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V6 => b"roundhouse/client/6",
            Self::Admin1 => RecoveryV1::WIRE.id().as_bytes(),
            Self::Legacy => CLIENT_ALPN,
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        Self::SUPPORTED.iter().copied().find(|protocol| protocol.alpn() == alpn)
    }
}
