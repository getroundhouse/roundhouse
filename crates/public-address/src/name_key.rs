use aws_lc_rs::signature::{KeyPair as _, ML_DSA_87, ML_DSA_87_SIGNING, PqdsaKeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::{HubName, base64_text};

/// The key a hub keeps only for its name, which is the hash of the public half. It's an ML-DSA-87 key, the
/// largest kind, since the name can't outlast it.
pub struct NameKey(PqdsaKeyPair);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PublicNameKey(#[serde(with = "base64_text")] Vec<u8>);

/// AWS-LC failed, such as when it's out of memory.
#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
#[error("the key for the hub's name couldn't be used")]
pub struct NameKeyFailed;

impl NameKey {
    /// The same key each time for the same seed, so the seed is what a hub keeps, and has to be random.
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self, NameKeyFailed> {
        PqdsaKeyPair::from_seed(&ML_DSA_87_SIGNING, seed).map(Self).map_err(|_| NameKeyFailed)
    }

    pub fn public(&self) -> PublicNameKey {
        PublicNameKey(self.0.public_key().as_ref().to_vec())
    }

    pub(crate) fn sign(&self, message: &[u8]) -> Result<Vec<u8>, NameKeyFailed> {
        let mut signature = vec![0; ML_DSA_87_SIGNING.signature_len()];
        self.0.sign(message, &mut signature).map_err(|_| NameKeyFailed)?;
        Ok(signature)
    }
}

impl PublicNameKey {
    pub fn hub(&self) -> HubName {
        HubName::hash_of(&self.0)
    }

    pub(crate) fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        UnparsedPublicKey::new(&ML_DSA_87, &self.0).verify(message, signature).is_ok()
    }
}
