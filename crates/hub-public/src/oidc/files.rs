use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::{Method, Request, Response};
use serde::Serialize;

use super::signing_key::{ALGORITHM, PublicKey};

/// Where every OIDC issuer has this one.
const DISCOVERY: &str = "/.well-known/openid-configuration";
const KEYS: &str = "/.well-known/jwks.json";

/// What a service reads to check the hub's tokens. Anyone can read it, and it says nothing of the hub's projects.
#[derive(Clone)]
pub(crate) struct Files {
    discovery: Bytes,
    keys: Bytes,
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

    /// `None` for anything else.
    pub(crate) fn answer<B>(&self, request: &Request<B>) -> Option<Response<Full<Bytes>>> {
        if !matches!(*request.method(), Method::GET | Method::HEAD) {
            return None;
        }
        let file = match request.uri().path() {
            DISCOVERY => &self.discovery,
            KEYS => &self.keys,
            _ => return None,
        };
        let mut response = Response::new(Full::new(file.clone()));
        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        Some(response)
    }
}
