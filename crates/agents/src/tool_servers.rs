use std::path::PathBuf;

use protocol::capability::setup::{ServerName, ServerState, ToolServerState};
use protocol::model::ToolServerId;
use protocol::worker::{BROWSER_SERVER, COMPUTER_SERVER, TOOLS_SERVER, ToolsToken};

#[derive(Clone, Debug)]
pub struct ToolServers {
    pub tools_url: String,
    /// Where the worker serves the browser's tools, which an agent launched while the hub's browser is on is given.
    pub browser_url: Option<String>,
    /// Where the worker serves the computer's tools, which an agent launched while computer use is on is given.
    pub computer_url: Option<String>,
    pub hubs: Vec<HubToolServer>,
    pub token: ToolsToken,
    /// It holds the token, so on Unix only its user can read it, and it's out of the worktree, where the agent and git
    /// would see it.
    pub config: PathBuf,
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
    pub(crate) fn named(&self) -> impl Iterator<Item = (&str, &str)> {
        let the_workers = [TOOLS_SERVER, BROWSER_SERVER, COMPUTER_SERVER];
        debug_assert!(self.hubs.iter().all(|server| !the_workers.contains(&server.name.as_str())));
        let browser = self.browser_url.as_deref().map(|url| (BROWSER_SERVER, url));
        let computer = self.computer_url.as_deref().map(|url| (COMPUTER_SERVER, url));
        let hubs = self.hubs.iter().map(|server| (server.name.as_str(), server.url.as_str()));
        std::iter::once((TOOLS_SERVER, self.tools_url.as_str())).chain(browser).chain(computer).chain(hubs)
    }

    /// They're told by name, since a CLI says nothing else of one. That's right of a server its own settings have under
    /// the same name too, as each CLI's reference in `docs/reference/` says.
    pub fn saying_which_are_the_hubs(&self, mut said: Vec<ToolServerState>) -> Vec<ToolServerState> {
        for server in &mut said {
            let hubs = self.hubs.iter().find(|hubs| hubs.name == server.name);
            server.hubs = hubs.map(|hubs| hubs.id.clone());
        }
        for hubs in &self.hubs {
            if !said.iter().any(|server| server.name == hubs.name) {
                said.push(ToolServerState {
                    name: hubs.name.clone(),
                    hubs: Some(hubs.id.clone()),
                    state: ServerState::Unknown,
                    error: None,
                    tools: None,
                    connects_again: None,
                });
            }
        }
        said
    }

    pub(crate) fn authorization(&self) -> String {
        format!("Bearer {}", self.token.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
        ToolServerState {
            name: name.into(),
            hubs: hubs.map(Into::into),
            state,
            error: None,
            tools: None,
            connects_again: None,
        }
    }

    #[test]
    fn what_an_agent_says_of_its_servers_says_which_are_the_hubs_and_each_of_those_it_was_launched_with() {
        let hubs = |id: &str, name: &str| HubToolServer { id: id.into(), name: name.into(), url: String::new() };
        let launched = ToolServers {
            tools_url: String::new(),
            browser_url: None,
            computer_url: None,
            hubs: vec![hubs("t-1", "Linear"), hubs("t-2", "Runbooks")],
            token: ToolsToken::new("token"),
            config: PathBuf::new(),
        };
        let agents = vec![
            said("linear", None, ServerState::Failed),
            said("Linear", None, ServerState::Connected),
            said("docs", None, ServerState::Starting),
        ];

        let servers = launched.saying_which_are_the_hubs(agents);

        let whole = [
            said("linear", None, ServerState::Failed),
            said("Linear", Some("t-1"), ServerState::Connected),
            said("docs", None, ServerState::Starting),
            said("Runbooks", Some("t-2"), ServerState::Unknown),
        ];
        assert_eq!(servers, whole);
    }
}
