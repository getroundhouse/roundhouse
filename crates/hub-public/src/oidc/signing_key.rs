use std::path::{Path, PathBuf};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::encoding::{AsDer as _, Pkcs8V1Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use data_encoding::BASE64URL_NOPAD;
use public_address::base64_text;
use serde::{Deserialize, Serialize};

const FILE: &str = "oidc-signing-key.json";

/// The one kind AWS, Google Cloud and Azure all document.
pub(super) const ALGORITHM: &str = "RS256";

#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(with = "base64_text")]
    pkcs8: Vec<u8>,
}

/// What signs the hub's tokens. A role's trust policy doesn't name it, so another can take its place.
pub(super) struct SigningKey {
    pair: KeyPair,
    public: PublicKey,
}

/// As a key set lists it, from RFC 7517.
#[derive(Serialize, Clone)]
pub(super) struct PublicKey {
    alg: &'static str,
    e: String,
    pub(super) kid: String,
    kty: &'static str,
    n: String,
    #[serde(rename = "use")]
    used_for: &'static str,
}

#[derive(thiserror::Error, Debug)]
pub enum SigningKeyFailed {
    #[error("reading or writing {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    /// Says no more, since the file holds the key.
    #[error("{path} isn't in a form this build reads")]
    Unreadable { path: PathBuf },
    #[error("making or using an RSA key failed")]
    Rsa(#[from] aws_lc_rs::error::Unspecified),
    #[error("writing a key as JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl SigningKey {
    /// Kept in a file only the hub's user can read. One it can't read is an error rather than replaced, so nothing is
    /// lost before someone looks. A hub that's stopping can still be making one as the next hub starts, so both take
    /// the first.
    pub(super) fn read_or_make(dir: &Path) -> Result<Self, SigningKeyFailed> {
        let path = dir.join(FILE);
        let io = |source| SigningKeyFailed::Io { path: path.clone(), source };
        let read = match std::fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                private_files::write_unless_there(&path, &made()?).map_err(io)?;
                std::fs::read(&path)
            }
            read => read,
        };
        serde_json::from_slice::<Kept>(&read.map_err(io)?)
            .ok()
            .and_then(|kept| KeyPair::from_pkcs8(&kept.pkcs8).ok())
            .map(Self::new)
            .ok_or_else(|| SigningKeyFailed::Unreadable { path: path.clone() })
    }

    fn new(pair: KeyPair) -> Self {
        let public = PublicKey::of(&pair);
        Self { pair, public }
    }

    pub(super) fn public(&self) -> &PublicKey {
        &self.public
    }

    pub(super) fn sign(&self, text: &str) -> Result<Vec<u8>, SigningKeyFailed> {
        let mut signature = vec![0; self.pair.public_modulus_len()];
        self.pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text.as_bytes(), &mut signature)?;
        Ok(signature)
    }
}

/// A new key, as its file holds it.
fn made() -> Result<Vec<u8>, SigningKeyFailed> {
    let pair = KeyPair::generate(KeySize::Rsa3072)?;
    let der: Pkcs8V1Der<'_> = pair.as_der()?;
    Ok(serde_json::to_vec(&Kept { pkcs8: der.as_ref().to_vec() })?)
}

impl PublicKey {
    fn of(pair: &KeyPair) -> Self {
        let key = pair.public_key();
        let text = |number: &[u8]| BASE64URL_NOPAD.encode(number);
        let e = text(key.exponent().big_endian_without_leading_zero());
        let n = text(key.modulus().big_endian_without_leading_zero());
        // RFC 7638 has a key named by the hash of exactly this text.
        let named_by = format!(r#"{{"e":"{e}","kty":"RSA","n":"{n}"}}"#);
        let kid = text(digest(&SHA256, named_by.as_bytes()).as_ref());
        Self { alg: ALGORITHM, e, kid, kty: "RSA", n, used_for: "sig" }
    }
}
