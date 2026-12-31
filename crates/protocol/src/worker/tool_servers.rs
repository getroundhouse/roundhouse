use serde::{Deserialize, Serialize};

use crate::capability::setup::ServerName;
use crate::model::{ToolServerHeader, ToolServerId, ToolServerName, ToolServerUrl, ToolSignInId};

/// All of them each time, so sending it twice is the same as once. A call under way goes on as it began, but a stream
/// of events ends if the server leaves the set or changes URL or credential. Renewing a sign-in keeps the stream.
/// The worker keeps them in memory only, so each hub that connects sets them again.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolServersSet {
    #[n(1)]
    pub servers: Vec<ProxiedServer>,
    /// The built-in server has no URL or credentials to send. An older hub omits its catalog.
    #[n(2)]
    pub roundhouse: Option<super::catalog::ToolCatalog>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxiedServer {
    /// Names its path on the worker, so a running agent reaches it whatever else of it changes.
    #[n(1)]
    pub id: ToolServerId,
    /// What agents are given it as, which the hub makes with [`ToolServerName::for_agents`].
    #[n(2)]
    pub name: ServerName,
    /// Names the server in what an agent is told when a call fails.
    #[n(3)]
    pub label: ToolServerName,
    #[n(4)]
    pub url: ToolServerUrl,
    /// What each request to it carries. `None` for a server that needs no key, and for one that needs signing in to.
    #[n(5)]
    pub header: Option<ServerHeader>,
    /// `None` for a server that isn't signed in to. A worker that doesn't know of it sends what the header says.
    #[n(6)]
    pub sign_in: Option<ServerSignIn>,
    /// Stays the same through token renewal. Absent for older hubs and servers without an active sign-in.
    #[n(7)]
    pub signed_in_by: Option<ToolSignInId>,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerSignIn {
    /// A worker whose server refuses `token` asks for another, as [`RenewToolServer`](super::RenewToolServer) says.
    #[n(1)]
    Works {
        #[n(1)]
        token: TokenNumber,
    },
    /// The person has to sign in, so the worker answers each call itself, and says so.
    #[n(2)]
    NeedsSignIn,
    /// Calls go with the header, if there's one, and no other is asked for.
    #[n(3)]
    Unknown,
}

/// The number of one of a server's access tokens. Each token its sign-in is given has a higher one, through signing in
/// to it again too, so it also says whether what the hub has is what it had.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(transparent)]
pub struct TokenNumber(u64);

impl TokenNumber {
    pub const FIRST: TokenNumber = TokenNumber(1);

    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerHeader {
    #[n(1)]
    pub name: ToolServerHeader,
    #[n(2)]
    pub value: ServerHeaderValue,
}

impl ServerHeader {
    pub fn bearer(access_token: &str) -> Self {
        let value = ServerHeaderValue::new(format!("Bearer {access_token}"));
        Self { name: ToolServerHeader::authorization(), value }
    }
}

crate::tokens!(
    /// The worker sends it only to the server's own origin, and no agent is given it.
    #[rrpc::message(transparent)]
    ServerHeaderValue,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_reads_back_as_it_was_set_with_a_header_and_without() {
        let header = ServerHeader {
            name: ToolServerHeader::typed("Authorization").unwrap(),
            value: ServerHeaderValue::new("Bearer made-up"),
        };
        let server = ProxiedServer {
            id: "t-1".into(),
            name: "linear_northwind".into(),
            label: ToolServerName::typed("Linear (Northwind)").unwrap(),
            url: ToolServerUrl::typed("https://mcp.example.com/mcp").unwrap(),
            header: Some(header),
            sign_in: None,
            signed_in_by: None,
        };
        let keyless = ProxiedServer { header: None, ..server.clone() };
        let works = Some(ServerSignIn::Works { token: TokenNumber::FIRST });
        let signed_in = ProxiedServer { sign_in: works, signed_in_by: Some("first".into()), ..server.clone() };
        let needs = ProxiedServer { header: None, sign_in: Some(ServerSignIn::NeedsSignIn), ..server.clone() };
        let set = ToolServersSet { roundhouse: None, servers: vec![server, keyless, signed_in, needs] };
        assert_eq!(rrpc::decode(&rrpc::encode(set.clone()).unwrap()), Ok(set));
    }
}
