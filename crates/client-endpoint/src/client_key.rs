use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::SecretKey;

use crate::DialError;

/// A client's secret key, which is its identity: the hub knows it, and admits it, by the public key. Each kind of client
/// keeps it its own way, as text, such as the app in the system's credential store and the command line in a file only
/// its user can read, so this holds no path and makes no file.
#[derive(Clone)]
pub struct ClientKey(SecretKey);

impl ClientKey {
    /// A new key.
    #[must_use]
    pub fn make() -> Self {
        Self(SecretKey::generate())
    }

    /// The key as text, the 32 bytes in unpadded base64url.
    #[must_use]
    pub fn to_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.to_bytes())
    }

    /// The key `text` is, as [`ClientKey::to_text`] writes it.
    pub fn from_text(text: &str) -> Result<Self, DialError> {
        let bytes: [u8; 32] = URL_SAFE_NO_PAD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(DialError::NotAClientKey)?;
        Ok(Self(SecretKey::from_bytes(&bytes)))
    }

    /// The public key, as iroh writes it, which is what a hub lists.
    #[must_use]
    pub fn public(&self) -> String {
        self.0.public().to_string()
    }

    pub(crate) fn secret(&self) -> SecretKey {
        self.0.clone()
    }
}

impl std::fmt::Debug for ClientKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClientKey({})", self.public())
    }
}
