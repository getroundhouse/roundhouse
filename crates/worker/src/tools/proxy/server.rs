use std::sync::Arc;

use protocol::capability::setup::ServerName;
use protocol::model::{ToolServerId, ToolServerName, ToolServerUrl, ToolSignInId};
use protocol::worker::{ProxiedServer, ServerHeader, ServerSignIn, TokenNumber};
use tokio::sync::watch;

use super::path::path_of;
use super::{Failure, Sent, UnderWay, Upstream};

#[derive(Default)]
pub(crate) struct Proxy {
    servers: watch::Sender<Vec<Arc<Server>>>,
    pub(super) under_way: UnderWay,
    pub(super) upstream: Upstream,
}

impl Proxy {
    /// A request under way goes on with the server it began with.
    pub(crate) fn set(&self, servers: Vec<ProxiedServer>) {
        self.servers.send_modify(|current| {
            *current = servers
                .into_iter()
                .map(|server| {
                    let previous = current.iter().find(|old| old.id == server.id);
                    Arc::new(Server::new(server, previous.map(Arc::as_ref)))
                })
                .collect();
        });
    }

    /// Ends when the hub removes the server or changes its URL or credential.
    pub(super) fn gone(&self, server: &Server) -> impl Future<Output = ()> + Send + 'static {
        let (mut servers, route) = (self.servers.subscribe(), server.route);
        async move {
            let gone = |servers: &Vec<Arc<Server>>| !servers.iter().any(|server| server.route == route);
            // An error says the worker has stopped serving.
            let _gone = servers.wait_for(gone).await;
        }
    }

    pub(in super::super) fn paths(&self) -> Vec<(ToolServerId, ServerName, String)> {
        let path = |server: &Arc<Server>| {
            (server.id.clone(), server.name.clone(), format!("{}?{}", path_of(&server.id), server.route))
        };
        self.servers.borrow().iter().map(path).collect()
    }

    pub(super) fn server(&self, id: &ToolServerId) -> Option<Arc<Server>> {
        self.servers.borrow().iter().find(|server| server.id == *id).cloned()
    }
}

pub(super) struct Server {
    pub(super) id: ToolServerId,
    name: ServerName,
    pub(super) label: ToolServerName,
    url: ToolServerUrl,
    credential: Option<Credential>,
    pub(super) route: uuid::Uuid,
    pub(super) target: Result<Target, Failure>,
}

#[derive(PartialEq, Eq)]
enum Credential {
    SignIn(ToolSignInId),
    Key(Option<ServerHeader>),
    NeedsSignIn,
    // Goes at worker protocol 8. Older hubs don't say which sign-in a token belongs to.
    Token(TokenNumber, Option<ServerHeader>),
}

impl Server {
    pub(super) fn new(server: ProxiedServer, previous: Option<&Self>) -> Self {
        let ProxiedServer { id, name, label, url, header, sign_in, signed_in_by } = server;
        let target = match sign_in {
            Some(ServerSignIn::NeedsSignIn) => Err(Failure::NeedsSignIn),
            sign_in => {
                let server = tool_server_http::Server::new(&url, header.as_ref());
                server.map(|server| Target { server, sign_in }).ok_or(Failure::Unusable)
            }
        };
        let credential = match (sign_in, signed_in_by) {
            (Some(ServerSignIn::Works { .. }), Some(by)) => Some(Credential::SignIn(by)),
            (Some(ServerSignIn::Works { token }), None) => Some(Credential::Token(token, header)),
            (None, _) => Some(Credential::Key(header)),
            (Some(ServerSignIn::NeedsSignIn), _) => Some(Credential::NeedsSignIn),
            (Some(ServerSignIn::Unknown), _) => None,
        };
        let same = previous
            .filter(|old| old.id == id && old.url == url && credential.is_some() && old.credential == credential);
        let route = same.map_or_else(uuid::Uuid::new_v4, |old| old.route);
        Self { id, name, label, url, credential, route, target }
    }
}

pub(super) struct Target {
    pub(super) server: tool_server_http::Server,
    sign_in: Option<ServerSignIn>,
}

impl Target {
    /// Which access token a request to it carries, if it's one the hub could have another of.
    pub(super) fn token(&self) -> Option<TokenNumber> {
        match self.sign_in? {
            ServerSignIn::Works { token } => Some(token),
            ServerSignIn::NeedsSignIn | ServerSignIn::Unknown => None,
        }
    }

    pub(super) fn sent(&self) -> Sent {
        match (&self.sign_in, self.server.keyed()) {
            (Some(_), _) => Sent::AccessToken,
            (None, true) => Sent::Key,
            (None, false) => Sent::Nothing,
        }
    }
}
