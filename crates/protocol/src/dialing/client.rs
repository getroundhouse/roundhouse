use super::CLIENT_ALPN;
use crate::client::v7::ClientV7;

/// The hub selects the first protocol it shares with the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientProtocol {
    /// Binary application calls on independent streams.
    V7,
    /// Goes at client protocol 8. The hub still accepts 6 while clients move to 7.
    V6,
    /// Unversioned JSON peers negotiate the application version in Hello.
    Legacy,
}

impl ClientProtocol {
    pub const SUPPORTED: &'static [Self] = &[Self::V7, Self::V6, Self::Legacy];

    pub const fn alpn(self) -> &'static [u8] {
        match self {
            Self::V7 => rrpc::protocol_id::<ClientV7>().as_bytes(),
            Self::V6 => b"roundhouse/client/6",
            Self::Legacy => CLIENT_ALPN,
        }
    }

    pub fn selected(alpn: &[u8]) -> Option<Self> {
        Self::SUPPORTED.iter().copied().find(|protocol| protocol.alpn() == alpn)
    }
}
