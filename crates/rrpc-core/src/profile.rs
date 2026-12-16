//! A profile is the wire contract selected before the first RPC. Services can add their own typed guarantees to it.

use crate::Spec;

pub trait Profile: 'static {
    const WIRE: Wire;
}

/// Both directions of a connection use one profile. The host chooses which services to expose.
pub trait Direction {
    type Profile: Profile;

    fn spec() -> Spec;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Initiator,
    Responder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wire {
    id: &'static str,
    frame_bytes: usize,
    zstd: bool,
}

impl Wire {
    /// The identifier fits one ALPN entry. Reserve the high four bits of a frame length for its encoding.
    pub const fn new(id: &'static str, frame_bytes: usize) -> Self {
        assert!(!id.is_empty() && id.len() <= 255);
        assert!(frame_bytes > 0 && frame_bytes < (1 << 28));
        Self { id, frame_bytes, zstd: false }
    }

    /// Require both peers to decode Zstandard as well as plain frames. Sending stays a local choice.
    #[must_use]
    pub const fn zstd(mut self) -> Self {
        self.zstd = true;
        self
    }

    pub const fn id(self) -> &'static str {
        self.id
    }

    pub const fn frame_bytes(self) -> usize {
        self.frame_bytes
    }

    pub const fn accepts_zstd(self) -> bool {
        self.zstd
    }
}
