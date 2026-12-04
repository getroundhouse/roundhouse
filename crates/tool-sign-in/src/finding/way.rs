use std::fmt;

use protocol::model::ToolScopes;
use serde::{Deserialize, Serialize};
use url::Url;

use protocol::model::ToolServerUrl;

/// Compared letter for letter, which is how one authorization server is told from another.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Issuer(String);

impl Issuer {
    pub(crate) fn new(issuer: impl Into<String>) -> Self {
        Self(issuer.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Issuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an authorization server takes both, MCP has Roundhouse use `Documents`.
#[derive(Clone, Debug)]
pub(crate) enum Takes {
    Documents,
    Registered { endpoint: Url },
}

#[derive(Clone, Debug)]
pub struct Way {
    pub(crate) server: ToolServerUrl,
    /// The server, as its metadata names it.
    pub(crate) resource: String,
    pub(crate) issuer: Issuer,
    pub(crate) authorization_endpoint: Url,
    pub(crate) token_endpoint: Url,
    pub(crate) takes: Takes,
    /// Whether the authorization server says who it is as it sends the person back, as RFC 9207 has it.
    pub(crate) says_iss: bool,
    pub(crate) scopes: ToolScopes,
    /// Whether the authorization server has the scope that asks for a refresh token.
    pub(crate) offline: bool,
}

impl Way {
    pub fn issuer(&self) -> &Issuer {
        &self.issuer
    }

    pub fn scopes(&self) -> &ToolScopes {
        &self.scopes
    }
}
