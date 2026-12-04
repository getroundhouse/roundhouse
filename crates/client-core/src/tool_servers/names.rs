use std::collections::HashMap;
use std::sync::Arc;

use protocol::capability::setup::{ServerName, ToolServerState};
use protocol::model::{ToolServer, ToolServerName};

/// What the person calls each of the hub's tool servers, by what a chat's agent calls it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolServerNames(Arc<HashMap<ServerName, ToolServerName>>);

impl ToolServerNames {
    /// Each name the run says it has is the server its worker says it is, so one renamed since the agent started still
    /// shows the person's name. A name it doesn't say, as of a call from an earlier run, is the one agents get now.
    pub(crate) fn of(servers: &[ToolServer], said: Option<&[ToolServerState]>) -> Self {
        let mut names: HashMap<_, _> =
            servers.iter().map(|server| (server.name.for_agents(), server.name.clone())).collect();
        for said in said.into_iter().flatten() {
            let theirs = said.hubs.as_ref().and_then(|id| servers.iter().find(|server| server.id == *id));
            match theirs {
                Some(server) => names.insert(said.name.clone(), server.name.clone()),
                // One set up in the CLI, or one the hub has since removed, which shows as the agent calls it.
                None => names.remove(&said.name),
            };
        }
        Self(Arc::new(names))
    }

    pub fn shown<'a>(&'a self, server: &'a ServerName) -> &'a str {
        self.0.get(server).map_or(server.as_str(), ToolServerName::as_str)
    }
}
