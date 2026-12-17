use rrpc::Profile;

use super::CLIENT_ALPN;
use crate::client::admin_v1::RecoveryV1;
use crate::client::v7::ClientV7;

/// The hub selects the first protocol it shares with the client. Keep every admin version available
/// across application breaks so an older client can still inspect and restart a newer hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientProtocol {
    /// Binary application calls on independent streams. Only offered by an explicit test listener.
    V7,
    /// Goes at client protocol 8. The hub still accepts 6 while clients move to 7.
    V6,
    Admin1,
    /// Older peers need this ALPN for Hello refusals and recovery even after their application version expires.
    Legacy,
}

impl ClientProtocol {
    pub const ADMIN: &'static [Self] = &[Self::Admin1, Self::Legacy];
    pub const SUPPORTED: &'static [Self] = &[Self::V6, Self::Admin1, Self::Legacy];

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V7 => ClientV7::WIRE.id().as_bytes(),
            Self::V6 => b"roundhouse/client/6",
            Self::Admin1 => RecoveryV1::WIRE.id().as_bytes(),
            Self::Legacy => CLIENT_ALPN,
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        // Goes at client protocol 7. The extra lookup lets tests select 7 before the hub advertises it.
        Self::SUPPORTED.iter().copied().chain([Self::V7]).find(|protocol| protocol.alpn() == alpn)
    }
}
