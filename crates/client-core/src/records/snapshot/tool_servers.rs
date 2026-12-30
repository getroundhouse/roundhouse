use std::collections::HashMap;
use std::sync::Arc;

use protocol::capability::setup::{ServerIcon, ServerName, ToolServerState};
use protocol::client::chat_controls::ChatControlState;
use protocol::model::{ChatId, Observation, ObservationKey, Observed, Project, RecordKey, ToolServer, ToolServerId};

use super::super::{HubRecords, Kept};
use super::Snapshot;
use crate::tool_servers::ToolServerNames;

pub(in super::super) type ServerArtwork = HashMap<ToolServerId, Kept<Arc<[ServerIcon]>>>;

impl HubRecords {
    /// Opening Settings can release the last chat reader. Keep just the artwork for each saved server.
    pub(in super::super) fn keep_artwork(&mut self, chat: &ChatId) {
        let key = ObservationKey::ChatToolServers { chat_id: chat.clone() };
        let Some(held) = self.observations.held.get(&key) else { return };
        let Observation::ChatToolServers { servers, .. } = &*held.copy else { return };
        for (id, icons) in artwork(servers) {
            if let Some(server) = self.records.held.get(&RecordKey::ToolServer { id: id.clone() }) {
                Arc::make_mut(&mut self.artwork).insert(id.clone(), Kept { copy: icons.clone(), taken: server.taken });
            }
        }
    }

    pub(in super::super) fn prune_artwork(&mut self) {
        if !self.artwork.is_empty() {
            Arc::make_mut(&mut self.artwork).retain(|id, art| {
                self.records.held.get(&RecordKey::ToolServer { id: id.clone() }).is_some_and(|s| s.taken == art.taken)
            });
        }
    }
}

fn artwork(servers: &Observed<Vec<ToolServerState>>) -> impl Iterator<Item = (&ToolServerId, &Arc<[ServerIcon]>)> {
    super::observed::said(servers)
        .into_iter()
        .flatten()
        .filter(|server| !server.icons.is_empty())
        .filter_map(|server| Some((server.hubs.as_ref()?, &server.icons)))
}

impl Snapshot {
    /// By name. Empty until they've arrived.
    pub fn tool_servers(&self) -> &[ToolServer] {
        &self.records.tool_servers
    }

    fn project_of(&self, chat: &ChatControlState) -> Option<&Project> {
        self.project(&self.workspace(&chat.workspace_id)?.project_id)
    }

    pub(crate) fn tool_servers_of(&self, chat: &ChatControlState) -> impl Iterator<Item = &ToolServer> {
        self.project_of(chat).into_iter().flat_map(|project| self.tool_servers_in(project))
    }

    pub fn tool_server_names(&self, chat: &ChatControlState) -> ToolServerNames {
        ToolServerNames::of(&self.records.tool_servers, self.project_of(chat), self.tool_servers_said(&chat.id))
    }

    pub fn tool_server(&self, id: &ToolServerId) -> Option<&ToolServer> {
        self.records.tool_servers.iter().find(|server| server.id == *id)
    }

    pub fn tool_servers_in<'a>(&'a self, project: &'a Project) -> impl Iterator<Item = &'a ToolServer> {
        self.tool_servers().iter().filter(|server| project.has_tool_server(&server.id))
    }

    pub fn tool_server_in_chat(&self, chat: &ChatId, name: &ServerName) -> Option<&ToolServerState> {
        self.tool_servers_said(chat)?.iter().find(|server| &server.name == name)
    }

    /// Only use artwork reported for this project's saved server. Names and URLs can belong to several accounts.
    pub fn tool_server_icons(&self, project: &Project) -> HashMap<ToolServerId, Arc<[ServerIcon]>> {
        let mut icons = HashMap::new();
        let reported = self.observations.all(|key| matches!(key, ObservationKey::ChatToolServers { .. }));
        for observation in reported {
            let Observation::ChatToolServers { servers, .. } = observation else { continue };
            for (id, picture) in artwork(servers) {
                if project.has_tool_server(id) {
                    icons.entry(id.clone()).or_insert_with(|| picture.clone());
                }
            }
        }
        for (id, saved) in self.artwork.iter() {
            if project.has_tool_server(id) {
                icons.entry(id.clone()).or_insert_with(|| saved.copy.clone());
            }
        }
        icons
    }
}
