//! Token endpoint authentication for a registration made outside Roundhouse.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use protocol::client::mcp_oauth::ClientSecret;
use serde::{Deserialize, Serialize};
use url::{Url, form_urlencoded};

use crate::fetch::{Answer, Caller};
use crate::{Client, ClientId, Failure, Issuer, Way};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supplied {
    pub(crate) id: ClientId,
    pub(crate) issuer: Issuer,
    pub(crate) secret: Option<ClientSecret>,
    pub(crate) method: Method,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Method {
    #[default]
    Public,
    Basic,
    Post,
}

impl Way {
    /// Choose one method before sending the code. Trying another could spend the code twice.
    pub fn supplied(&self, id: ClientId, secret: Option<ClientSecret>) -> Option<Client> {
        let takes = |name| self.methods.as_ref().is_some_and(|methods| methods.iter().any(|m| m == name));
        let method = match &secret {
            Some(s) if !valid_secret(s) => return None,
            Some(_) if takes("client_secret_post") => Method::Post,
            Some(_) if self.methods.is_none() || takes("client_secret_basic") => Method::Basic,
            // Slack's public PKCE apps don't have a secret even though its document lists only post.
            None if takes("none") || self.methods.is_none() || self.issuer.as_str() == "https://mcp.slack.com" => {
                Method::Public
            }
            _ => return None,
        };
        Some(Client::Supplied(Supplied { id, issuer: self.issuer.clone(), secret, method }))
    }
}

pub fn valid_secret(secret: &ClientSecret) -> bool {
    let value = secret.as_str();
    !value.trim().is_empty() && value.len() <= 4096 && value.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
}

impl Client {
    pub(crate) fn authentication(&self) -> (Method, Option<&ClientSecret>) {
        match self {
            Self::Supplied(app) => (app.method.clone(), app.secret.as_ref()),
            Self::Document | Self::Registered(_) => (Method::Public, None),
        }
    }
}

impl Method {
    pub(crate) fn is_public(&self) -> bool {
        *self == Self::Public
    }

    pub(crate) async fn exchange(
        &self,
        calls: &Caller<'_>,
        endpoint: &Url,
        id: &ClientId,
        secret: Option<&ClientSecret>,
        form: &[(&str, &str)],
    ) -> Result<Answer, Failure> {
        let mut form = form.to_vec();
        let basic = match (self, secret) {
            (Self::Public, None) => {
                form.push(("client_id", id.as_str()));
                None
            }
            (Self::Post, Some(value)) => {
                form.push(("client_id", id.as_str()));
                form.push(("client_secret", value.as_str()));
                None
            }
            (Self::Basic, Some(value)) => Some(basic(id.as_str(), value.as_str())),
            _ => return Err(Failure::NoTokens(crate::OauthError::new("invalid_client"))),
        };
        calls.post_authenticated(endpoint, &form, basic.as_deref()).await
    }
}

// RFC 6749 §2.3.1 uses form encoding for each half before HTTP Basic encoding.
fn basic(id: &str, secret: &str) -> String {
    let escape = |text: &str| form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
    format!("Basic {}", BASE64_STANDARD.encode(format!("{}:{}", escape(id), escape(secret))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_authentication_escapes_each_half_separately() {
        let header = basic("id:with space", "+&%:");
        assert_eq!(BASE64_STANDARD.decode(&header[6..]).unwrap(), b"id%3Awith+space:%2B%26%25%3A");
    }
}
