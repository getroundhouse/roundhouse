use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde::Deserialize;

use super::Registration;
use super::authorization::ISSUER;
use crate::{ClientId, SignInState};

#[derive(Deserialize)]
pub(super) struct Keys {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kid: String,
    kty: String,
    alg: String,
    #[serde(rename = "use")]
    purpose: String,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
    #[serde(default)]
    crit: Vec<String>,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    email: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    nbf: Option<i64>,
    nonce: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Several(Vec<String>),
}

impl Audience {
    fn takes(&self, client: &str, authorized: Option<&str>) -> bool {
        if authorized.is_some_and(|id| id != client) {
            return false;
        }
        match self {
            Self::One(id) => id == client,
            Self::Several(ids) => ids.iter().any(|id| id == client) && (ids.len() == 1 || authorized.is_some()),
        }
    }
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    BASE64_URL_SAFE_NO_PAD.decode(text).ok()
}

impl Keys {
    /// `OpenAI` publishes RS256 keys. Neither a signing algorithm nor a key location comes from the token.
    pub(super) fn identify(
        &self,
        token: &str,
        client: ClientId,
        nonce: &SignInState,
        now_ms: i64,
    ) -> Option<Registration> {
        let (signed, signature) = token.rsplit_once('.')?;
        let (header, body) = signed.split_once('.')?;
        let header: Header = serde_json::from_slice(&bytes(header)?).ok()?;
        if header.alg != "RS256" || !header.crit.is_empty() {
            return None;
        }
        let key = self
            .keys
            .iter()
            .find(|k| k.kid == header.kid && k.kty == "RSA" && k.alg == "RS256" && k.purpose == "sig")?;
        let public = RsaPublicKeyComponents { n: bytes(key.n.as_deref()?)?, e: bytes(key.e.as_deref()?)? };
        public.verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &bytes(signature)?).ok()?;
        let claims: Claims = serde_json::from_slice(&bytes(body)?).ok()?;
        let now = now_ms.div_euclid(1000);
        if claims.iss != ISSUER
            || claims.nonce != nonce.as_str()
            || claims.exp <= now
            || claims.nbf.is_some_and(|at| at > now)
            || !claims.aud.takes(client.as_str(), claims.azp.as_deref())
            || claims.sub.is_empty()
            || claims.email.trim().is_empty()
            || claims.email.chars().any(char::is_control)
        {
            return None;
        }
        Some(Registration { client, subject: claims.sub, email: claims.email })
    }
}
