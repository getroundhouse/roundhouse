use std::path::PathBuf;

use protocol::capability::setup::{BuiltInServer, ServerName, ServerState, ToolServerState};
use protocol::model::ToolServerId;
use protocol::worker::{BROWSER_SERVER, COMPUTER_SERVER, TOOLS_SERVER, ToolsToken};

#[derive(Clone, Debug)]
pub struct ToolServers {
    pub tools_url: String,
    /// Where the worker serves the browser's tools, which an agent launched while the hub's browser is on is given.
    pub browser_url: Option<String>,
    pub computer: Option<ComputerServer>,
    pub hubs: Vec<HubToolServer>,
    pub token: ToolsToken,
    /// It holds the token, so on Unix only its user can read it, and it's out of the worktree, where the agent and git
    /// would see it.
    pub config: PathBuf,
}

/// Only this launch can use its helper. Other servers keep the session token so a resumed CLI can find pending tasks.
#[derive(Clone, Debug)]
pub struct ComputerServer {
    pub url: String,
    pub token: ToolsToken,
}

/// Its `url` is where its worker serves it, never the server's URL.
#[derive(Clone, Debug)]
pub struct HubToolServer {
    pub id: ToolServerId,
    pub name: ServerName,
    pub url: String,
}

impl ToolServers {
    /// No two have one name, since the hub never names one [`TOOLS_SERVER`], [`BROWSER_SERVER`] or
    /// [`COMPUTER_SERVER`]. The hub's names have no dot, which would be a level in a dotted key of Codex's config.
    pub(crate) fn named(&self) -> impl Iterator<Item = (&str, &str, &ToolsToken)> {
        let the_workers = [TOOLS_SERVER, BROWSER_SERVER, COMPUTER_SERVER];
        debug_assert!(self.hubs.iter().all(|server| !the_workers.contains(&server.name.as_str())));
        let browser = self.browser_url.as_deref().map(|url| (BROWSER_SERVER, url, &self.token));
        let computer = self.computer.as_ref().map(|server| (COMPUTER_SERVER, server.url.as_str(), &server.token));
        let hubs = self.hubs.iter().map(|server| (server.name.as_str(), server.url.as_str(), &self.token));
        std::iter::once((TOOLS_SERVER, self.tools_url.as_str(), &self.token)).chain(browser).chain(computer).chain(hubs)
    }

    pub(crate) fn with_authorization(&self) -> impl Iterator<Item = (&str, &str, String)> {
        self.named().map(|(name, url, token)| (name, url, authorization(token)))
    }

    /// Identify the built-ins and saved servers the worker gave the CLI. A connection under the same name
    /// uses the worker's URL, as each CLI's reference in `docs/reference/` says.
    pub fn with_sources(&self, mut said: Vec<ToolServerState>) -> Vec<ToolServerState> {
        for server in &mut said {
            let hubs = self.hubs.iter().find(|hubs| hubs.name == server.name);
            server.hubs = hubs.map(|hubs| hubs.id.clone());
            server.built_in = match server.name.as_str() {
                TOOLS_SERVER => Some(BuiltInServer::Roundhouse),
                BROWSER_SERVER if self.browser_url.is_some() => Some(BuiltInServer::Browser),
                COMPUTER_SERVER if self.computer.is_some() => Some(BuiltInServer::Computer),
                _ => None,
            };
        }
        for hubs in &self.hubs {
            if !said.iter().any(|server| server.name == hubs.name) {
                said.push(ToolServerState {
                    hubs: Some(hubs.id.clone()),
                    ..ToolServerState::new(hubs.name.clone(), ServerState::Unknown)
                });
            }
        }
        said
    }
}

pub(crate) fn authorization(token: &ToolsToken) -> String {
    format!("Bearer {}", token.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
        ToolServerState { hubs: hubs.map(Into::into), ..ToolServerState::new(name.into(), state) }
    }

    #[test]
    fn what_an_agent_says_of_its_servers_says_which_are_the_hubs_and_each_of_those_it_was_launched_with() {
        let hubs = |id: &str, name: &str| HubToolServer { id: id.into(), name: name.into(), url: String::new() };
        let mut launched = ToolServers {
            tools_url: String::new(),
            browser_url: None,
            computer: None,
            hubs: vec![hubs("t-1", "Linear"), hubs("t-2", "Runbooks")],
            token: ToolsToken::new("token"),
            config: PathBuf::new(),
        };
        let agents = vec![
            said("linear", None, ServerState::Failed),
            said("Linear", None, ServerState::Connected),
            said("docs", None, ServerState::Starting),
        ];

        let servers = launched.with_sources(agents);

        let whole = [
            said("linear", None, ServerState::Failed),
            said("Linear", Some("t-1"), ServerState::Connected),
            said("docs", None, ServerState::Starting),
            said("Runbooks", Some("t-2"), ServerState::Unknown),
        ];
        assert_eq!(servers, whole);

        let built_in = |given: &ToolServers| {
            let said =
                [TOOLS_SERVER, BROWSER_SERVER, COMPUTER_SERVER].map(|name| said(name, None, ServerState::Connected));
            let kept = given.with_sources(said.to_vec());
            kept.iter().take(3).map(|server| server.built_in).collect::<Vec<_>>()
        };
        let tools = Some(BuiltInServer::Roundhouse);
        assert_eq!(built_in(&launched), [tools, None, None], "the CLI's own browser and computer");
        launched.browser_url = Some("http://localhost/browser".into());
        assert_eq!(built_in(&launched), [tools, Some(BuiltInServer::Browser), None]);
        launched.computer =
            Some(ComputerServer { url: "http://localhost/computer".into(), token: ToolsToken::new("launch") });
        assert_eq!(built_in(&launched), [tools, Some(BuiltInServer::Browser), Some(BuiltInServer::Computer)]);
    }
}
