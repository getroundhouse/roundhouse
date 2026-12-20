//! `mcp_set_servers` replaces only the servers earlier sets named, so one from `--mcp-config` stays until a set names
//! it, and goes with the next that doesn't, as `docs/reference/claude-cli.md` says.

use std::collections::BTreeSet;

use protocol::capability::setup::ServerName;
use serde_json::{Map, Value, json};

use super::{ClaudeProcess, write_line};
use crate::{AgentError, AgentOutput, HubToolServer, ToolServers};

/// The hub's servers the CLI has, as its worker serves them.
#[derive(Default)]
pub(super) struct Given {
    tools: Option<ToolServers>,
    /// Those it was launched with that no set has named, which a set leaves as they are.
    unnamed: BTreeSet<ServerName>,
}

impl Given {
    pub(super) fn launched_with(tools: Option<&ToolServers>) -> Self {
        let unnamed = tools.iter().flat_map(|tools| tools.hubs.iter().map(|hub| hub.name.clone())).collect();
        Self { tools: tools.cloned(), unnamed }
    }

    /// The servers a launch in its place has, which no set has named.
    pub(super) fn relaunched(&mut self) -> Option<Vec<HubToolServer>> {
        let hubs = self.tools.as_ref()?.hubs.clone();
        self.unnamed = hubs.iter().map(|hub| hub.name.clone()).collect();
        Some(hubs)
    }

    /// The sets that give it `hubs`, in order: one that names those it was launched with and has to let go of, if any,
    /// and then one without them.
    fn sets(&mut self, hubs: Vec<HubToolServer>) -> Option<Sets> {
        let tools = self.tools.as_mut()?;
        let has = |hubs: &[HubToolServer], name: &ServerName| hubs.iter().any(|hub| hub.name == *name);
        let added = hubs.iter().filter(|hub| !has(&tools.hubs, &hub.name)).map(|hub| hub.name.clone()).collect();
        let gone = tools.hubs.iter().filter(|had| !has(&hubs, &had.name)).map(|had| had.name.clone()).collect();
        let named: Vec<&HubToolServer> = hubs.iter().filter(|hub| !self.unnamed.contains(&hub.name)).collect();
        let unnamed_going = |had: &&HubToolServer| self.unnamed.contains(&had.name) && !has(&hubs, &had.name);
        let going: Vec<&HubToolServer> = tools.hubs.iter().filter(unnamed_going).collect();
        let authorization = crate::tool_servers::authorization(&tools.token);
        let set = |servers: &[&HubToolServer]| servers_of(servers, &authorization);
        let mut lines = Vec::new();
        if !going.is_empty() {
            lines.push(set(&[named.as_slice(), going.as_slice()].concat()));
        }
        lines.push(set(&named));
        for had in going {
            self.unnamed.remove(&had.name);
        }
        tools.hubs = hubs;
        Some(Sets { lines, added, gone })
    }
}

struct Sets {
    lines: Vec<Value>,
    added: Vec<ServerName>,
    gone: Vec<ServerName>,
}

fn servers_of(servers: &[&HubToolServer], authorization: &str) -> Value {
    let headers = json!({ "Authorization": authorization });
    let named =
        servers.iter().map(|hub| (hub.name.to_string(), json!({"type": "http", "url": hub.url, "headers": headers})));
    Value::Object(named.collect::<Map<String, Value>>())
}

impl ClaudeProcess {
    /// Doesn't wait for the answer, which says how each server it named came out once the CLI has tried them, and
    /// which the reader takes in order with everything else the CLI says.
    pub(in super::super) async fn set_tool_servers(&self, hubs: Vec<HubToolServer>) -> Result<(), AgentError> {
        let sets = self.shared.given.lock().sets(hubs);
        let Some(Sets { lines, added, gone }) = sets else {
            return Err(AgentError::UnknownRequest("the agent was started without the hub's MCP servers".into()));
        };
        let asked: Vec<String> = lines.iter().map(|_| uuid::Uuid::new_v4().to_string()).collect();
        // Before any is written, so an answer can't arrive first and be missed.
        let starting = self.shared.tool_servers.lock().setting(&asked, &added, &gone);
        self.shared.run.emit(AgentOutput::Report(starting)).await;
        for (request_id, servers) in asked.iter().zip(lines) {
            let line = json!({"type": "control_request", "request_id": request_id,
                "request": {"subtype": "mcp_set_servers", "servers": servers}});
            if let Err(e) = write_line(&self.shared, &line).await {
                self.shared.tool_servers.lock().unasked(request_id);
                return Err(e);
            }
        }
        Ok(())
    }
}
