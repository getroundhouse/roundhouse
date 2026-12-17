use std::fmt;

use protocol::model::{ToolScopes, ToolServerUrl};
use serde::{Deserialize, Serialize};
use url::Url;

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
    Manual(protocol::client::tool_sign_ins::NoToolSignIn),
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
    pub(crate) offered: ToolScopes,
    pub(crate) required: ToolScopes,
    pub(crate) methods: Option<Vec<String>>,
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

const GOOGLE: &str = "https://accounts.google.com";

impl Issuer {
    pub(crate) fn is_google(&self) -> bool {
        self.as_str() == GOOGLE
    }
}

/// Workspace publishes a trailing slash in the resource document. Discover Google's canonical issuer
/// only for its Workspace servers. Metadata, stored keys and callback iss still match byte for byte.
pub(super) fn discovery_issuer<'a>(resource: &Url, named: &'a str) -> &'a str {
    if named == "https://accounts.google.com/"
        && resource.scheme() == "https"
        && resource.port().is_none()
        && resource
            .host_str()
            .is_some_and(|host| host.ends_with("mcp.googleapis.com") && host.matches('.').count() == 2)
    {
        GOOGLE
    } else {
        named
    }
}

impl Way {
    pub fn setup(&self) -> protocol::client::mcp_oauth::Setup {
        use protocol::client::mcp_oauth::Setup;
        match self.takes {
            Takes::Manual(_) => Setup::Registered,
            Takes::Documents => Setup::ClientDocument,
            Takes::Registered { .. } => Setup::Dynamic,
        }
    }

    pub fn offered(&self) -> &ToolScopes {
        &self.offered
    }

    /// When the server offers offline access as a permission, respect its checkbox. Otherwise ask
    /// for a refresh token as usual, provided that leaves room for every permission chosen.
    pub fn reviewed_scopes(&self, scopes: ToolScopes) -> Option<ToolScopes> {
        if !self.offline || crate::offline_access::has_offline(&self.offered) {
            return Some(scopes);
        }
        let asked = crate::offline_access::offline(scopes.clone());
        asked.has_all(&scopes).then_some(asked)
    }

    pub fn required(&self) -> &ToolScopes {
        &self.required
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_google_workspace_can_name_the_documented_google_alias() {
        let slash = "https://accounts.google.com/";
        for host in ["drivemcp", "gmailmcp", "calendarmcp"] {
            let url = Url::parse(&format!("https://{host}.googleapis.com/mcp/v1")).unwrap();
            assert_eq!(discovery_issuer(&url, slash), GOOGLE);
            for other in
                ["https://example.net/", "https://accounts.google.com/tenant/", "https://accounts.google.com//"]
            {
                assert_eq!(discovery_issuer(&url, other), other);
            }
        }
        for other in
            ["https://mcp.googleapis.com.example.com", "https://other.example", "http://drivemcp.googleapis.com"]
        {
            assert_eq!(discovery_issuer(&Url::parse(other).unwrap(), slash), slash);
        }
    }
}
