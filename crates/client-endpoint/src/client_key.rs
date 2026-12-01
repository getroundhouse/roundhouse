use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::SecretKey;

use crate::DialError;

/// Each kind of client keeps it its own way, such as the app in the system's credential store, so this makes no file.
#[derive(Clone)]
pub struct ClientKey(SecretKey);

impl ClientKey {
    #[must_use]
    pub fn make() -> Self {
        Self(SecretKey::generate())
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.to_bytes())
    }

    pub fn from_text(text: &str) -> Result<Self, DialError> {
        let bytes: [u8; 32] = URL_SAFE_NO_PAD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(DialError::NotAClientKey)?;
        Ok(Self(SecretKey::from_bytes(&bytes)))
    }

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
