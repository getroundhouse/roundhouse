use hyper::body::Bytes;
use serde::Serialize;

use super::signing_key::{ALGORITHM, PublicKey};

/// Where every OIDC issuer has this one.
pub(crate) const DISCOVERY: &str = "/.well-known/openid-configuration";
pub(crate) const KEYS: &str = "/.well-known/jwks.json";

/// What a service reads to check the hub's tokens. Anyone can read it, and it says nothing of the hub's projects.
#[derive(Clone)]
pub(crate) struct Files {
    pub(crate) discovery: Bytes,
    pub(crate) keys: Bytes,
}

/// What `OpenID` Connect Discovery requires, for an issuer that nobody signs in to.
#[derive(Serialize)]
struct Discovery<'a> {
    issuer: &'a str,
    jwks_uri: String,
    response_types_supported: [&'static str; 1],
    subject_types_supported: [&'static str; 1],
    id_token_signing_alg_values_supported: [&'static str; 1],
    claims_supported: [&'static str; 6],
}

#[derive(Serialize)]
struct KeySet<'a> {
    keys: [&'a PublicKey; 1],
}

impl Files {
    pub(super) fn new(issuer: &str, key: &PublicKey) -> serde_json::Result<Self> {
        let discovery = Discovery {
            issuer,
            jwks_uri: format!("{issuer}{KEYS}"),
            response_types_supported: ["id_token"],
            subject_types_supported: ["public"],
            id_token_signing_alg_values_supported: [ALGORITHM],
            claims_supported: ["aud", "exp", "iat", "iss", "sub", "workspace_id"],
        };
        Ok(Self {
            discovery: serde_json::to_vec(&discovery)?.into(),
            keys: serde_json::to_vec(&KeySet { keys: [key] })?.into(),
        })
    }
}
