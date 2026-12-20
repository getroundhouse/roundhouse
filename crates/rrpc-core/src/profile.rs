//! A profile is the wire contract selected before the first RPC. Services can add their own typed guarantees to it.

use crate::Spec;

// Change this suffix when framing, encoding or exchange rules break compatibility.
const WIRE_VERSION: &str = "/rrpc/2";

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
    application: &'static str,
    frame_bytes: usize,
    zstd: bool,
}

impl Wire {
    /// Supply the application name and version. The complete identifier must fit one ALPN entry.
    pub const fn new(application: &'static str, frame_bytes: usize) -> Self {
        assert!(!application.is_empty(), "missing application protocol");
        assert!(application.len() + WIRE_VERSION.len() <= 255, "protocol identifier exceeds 255 bytes");
        // Reserve the high four bits of a frame length for its encoding.
        assert!(frame_bytes > 0 && frame_bytes < (1 << 28));
        Self { application, frame_bytes, zstd: false }
    }

    /// Require both peers to decode Zstandard as well as plain frames. Sending stays a local choice.
    #[must_use]
    pub const fn zstd(mut self) -> Self {
        self.zstd = true;
        self
    }

    const fn identifier(self) -> [u8; 255] {
        let mut bytes = [0; 255];
        let (application, rest) = bytes.split_at_mut(self.application.len());
        application.copy_from_slice(self.application.as_bytes());
        rest.split_at_mut(WIRE_VERSION.len()).0.copy_from_slice(WIRE_VERSION.as_bytes());
        bytes
    }

    pub const fn frame_bytes(self) -> usize {
        self.frame_bytes
    }

    pub const fn accepts_zstd(self) -> bool {
        self.zstd
    }
}

/// The exact protocol to negotiate in ALPN or a transport preface. Form it once per profile at compile time.
pub const fn protocol_id<P: Profile>() -> &'static str {
    const {
        let bytes = const { &P::WIRE.identifier() };
        let len = P::WIRE.application.len() + WIRE_VERSION.len();
        match std::str::from_utf8(bytes.split_at(len).0) {
            Ok(id) => id,
            Err(_) => panic!("both parts of a protocol identifier are UTF-8"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Store;

    impl Profile for Store {
        const WIRE: Wire = Wire::new("store/1", 1024);
    }

    #[test]
    fn the_profile_names_only_the_application() {
        assert_eq!(protocol_id::<Store>(), "store/1/rrpc/2");
    }

    #[test]
    #[should_panic(expected = "protocol identifier exceeds 255 bytes")]
    fn the_wire_version_counts_toward_the_alpn_limit() {
        let long = std::str::from_utf8(&[b'a'; 256 - WIRE_VERSION.len()]).unwrap();
        let _ = Wire::new(long, 1024);
    }
}
