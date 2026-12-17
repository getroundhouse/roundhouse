use std::io;
use std::num::NonZeroU16;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::endpoint::ExportKeyingMaterialError;
use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};

use crate::Connection;

/// One secret per pairing. Never put it in the public client list, a pairing link or a log.
#[derive(Clone)]
pub struct DiscoveryKey([u8; 32]);

// A 96-bit nonce, the UDP port and the full SHA-256 tag take 62 base64url characters.
// The leading version makes the service instance exactly one 63-byte DNS label.
const PORT: usize = 12;
const TAG: usize = PORT + 2;
const SIZE: usize = TAG + 32;

impl DiscoveryKey {
    /// Both sides save this once, after successful pairing. A later connection exports a different key.
    pub fn derive(connection: &Connection) -> Result<Self, ExportKeyingMaterialError> {
        let mut key = [0; 32];
        connection.export_keying_material(&mut key, b"EXPORTER-Roundhouse-nearby-v1", b"bonjour-udp")?;
        Ok(Self(key))
    }

    /// Compare saved keys on an authenticated connection without sending a stable fingerprint.
    /// The result changes with the connection and never grants access.
    pub fn check(&self, connection: &Connection) -> Result<[u8; 16], ExportKeyingMaterialError> {
        let mut check = [0; 16];
        connection.export_keying_material(&mut check, b"EXPORTER-Roundhouse-nearby-check-v1", &self.0)?;
        Ok(check)
    }

    /// Only for the device's protected storage.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    fn mac(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, &self.0)
    }

    pub(super) fn name(&self, port: NonZeroU16) -> io::Result<String> {
        let mut record = [0; SIZE];
        SystemRandom::new().fill(&mut record[..PORT]).map_err(|_| io::Error::other("no discovery nonce"))?;
        record[PORT..TAG].copy_from_slice(&port.get().to_be_bytes());
        let tag = hmac::sign(&self.mac(), &record[..TAG]);
        record[TAG..].copy_from_slice(tag.as_ref());
        Ok(format!("1{}", URL_SAFE_NO_PAD.encode(record)))
    }

    /// Even a valid record can be replayed. Only iroh authenticates the hub at the candidate address.
    pub(super) fn recognize(&self, name: &[u8]) -> Option<NonZeroU16> {
        if name.len() != 63 || name[0] != b'1' {
            return None;
        }
        let mut record = [0; SIZE];
        URL_SAFE_NO_PAD.decode_slice(&name[1..], &mut record).ok()?;
        hmac::verify(&self.mac(), &record[..TAG], &record[TAG..]).ok()?;
        NonZeroU16::new(u16::from_be_bytes(record[PORT..TAG].try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_matching_pairing_recognizes_a_fresh_name_and_its_port() {
        let key = DiscoveryKey::from_bytes([3; 32]);
        let other = DiscoveryKey::from_bytes([4; 32]);
        let port = NonZeroU16::MAX;
        let name = key.name(port).unwrap();

        assert_eq!(name.len(), 63);
        assert_ne!(key.name(port).unwrap(), name);
        assert_eq!(key.recognize(name.as_bytes()), Some(port));
        assert_eq!(other.recognize(name.as_bytes()), None);
        for size in 0..name.len() {
            assert_eq!(key.recognize(&name.as_bytes()[..size]), None);
            let mut changed = name.as_bytes().to_vec();
            changed[size] = if changed[size] == b'A' { b'B' } else { b'A' };
            assert_eq!(key.recognize(&changed), None);
        }
        assert_eq!(key.recognize(&[b'!'; 63]), None);
        assert_eq!(key.recognize(&[b'1'; 512]), None);
    }
}
