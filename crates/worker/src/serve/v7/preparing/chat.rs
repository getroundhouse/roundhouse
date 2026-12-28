use std::collections::HashMap;
use std::sync::Arc;

use agents::HubToolServer;
use parking_lot::Mutex;
use protocol::attachment::{Attachment, AttachmentFile};
use protocol::client::error_chain;
use protocol::model::{AgentKind, SessionId, ToolServerId};
use protocol::worker::ToolsToken;
use protocol::worker::preparation::{ChatPreparation, Preparation, PrepareRefusal};
use protocol::worker::sessions::LaunchRequest;
use rrpc::{Context, Error, HandlerResult};
use tracing::warn;

use super::super::super::State;
use super::super::launching::{Ready, launch};
use super::super::service::Service;
use crate::session::{ConnectedSessions, Launch, PreparedChat};

/// The newest revision of each chat that one connection has asked for.
#[derive(Default)]
pub(in crate::serve::v7) struct Revisions(Mutex<HashMap<SessionId, u64>>);

impl Revisions {
    pub(super) fn begin(&self, id: &SessionId, revision: u64) -> Result<(), PrepareRefusal> {
        let mut newest = self.0.lock();
        let newest = newest.entry(id.clone()).or_insert(revision);
        if *newest > revision {
            return Err(PrepareRefusal::Superseded);
        }
        *newest = revision;
        Ok(())
    }

    /// Unless a newer one began meanwhile. A lost connection's can't replace what the next has prepared.
    pub(super) fn finish(
        &self,
        chats: &ConnectedSessions,
        id: SessionId,
        revision: u64,
        chat: Arc<dyn PreparedChat>,
    ) -> Result<(), PrepareRefusal> {
        let newest = self.0.lock();
        if newest.get(&id) != Some(&revision) {
            return Err(PrepareRefusal::Superseded);
        }
        chats.prepare(id, chat).map_err(|error| {
            if error == Error::Disconnected { PrepareRefusal::Superseded } else { PrepareRefusal::Stopping }
        })
    }
}

impl Preparation for Service {
    async fn prepare(
        &self,
        cx: Context,
        session: SessionId,
        chat: ChatPreparation,
    ) -> HandlerResult<Result<(), PrepareRefusal>> {
        cx.reply(self.prepared(session, chat).await)
    }
}

impl Service {
    async fn prepared(&self, session: SessionId, asked: ChatPreparation) -> Result<(), PrepareRefusal> {
        let ChatPreparation { revision, agent, launch, files } = asked;
        self.revisions.begin(&session, revision)?;
        let mut stopping = self.state.stopping.subscribe();
        let ready = async {
            let inputs = launch?;
            // A first download can take minutes.
            let cli = self.state.config.prepare_cli(agent, inputs.cli_source).await;
            Ok(Ready { cli: cli.map_err(|error| error_chain(&error))?, inputs })
        };
        let ready = tokio::select! {
            biased;
            _ = stopping.wait_for(|stopping| *stopping) => return Err(PrepareRefusal::Stopping),
            ready = ready => ready,
        };
        let chat = Chat { state: self.state.clone(), session: session.clone(), agent, ready, files };
        self.revisions.finish(&self.chats, session, revision, Arc::new(chat))
    }
}

pub(super) struct Chat {
    pub(super) state: Arc<State>,
    pub(super) session: SessionId,
    pub(super) agent: AgentKind,
    /// Why no agent can be launched, for the prompt that needs one.
    pub(super) ready: Result<Ready, String>,
    pub(super) files: Vec<AttachmentFile>,
}

impl Chat {
    fn tools_token(&self) -> Option<&ToolsToken> {
        self.ready.as_ref().ok().map(|ready| &ready.inputs.tools_token)
    }
}

impl PreparedChat for Chat {
    fn launch(&self, request: LaunchRequest) -> rrpc::Result<Launch> {
        if request.selection.agent != self.agent {
            return Err(Error::Conflict);
        }
        Ok(launch(&self.state, &self.session, self.ready.clone(), request))
    }

    fn files(&self, files: Vec<Attachment>) -> rrpc::Result<Vec<AttachmentFile>> {
        let placed = |file: Attachment| self.files.iter().find(|placed| placed.attachment.id == file.id).cloned();
        files.into_iter().map(|file| placed(file).ok_or(Error::Conflict)).collect()
    }

    /// What the agent reports from now on is matched to these servers, even if it goes on to refuse them.
    fn tool_servers(&self, ids: &[ToolServerId]) -> rrpc::Result<Vec<HubToolServer>> {
        let served = self.state.tools.addresses_now().ok_or(Error::Unavailable)?.servers;
        let caller =
            self.tools_token().and_then(|token| self.state.tools.caller_for(token)).ok_or(Error::Unavailable)?;
        let mut hubs = Vec::new();
        for id in ids {
            if let Some(hub) = served.iter().find(|hub| hub.id == *id) {
                hubs.push(hub.clone());
            } else {
                // The hub names only servers the worker had, so this one has gone since.
                warn!(
                    name: "agent.tool_server_unserved",
                    session_id = %self.session,
                    server_id = %id,
                    "An agent wasn't given one of the hub's MCP servers, since the worker no longer serves it"
                );
            }
        }
        if let Some(given) = &mut *caller.given.lock() {
            given.hubs.clone_from(&hubs);
        }
        Ok(hubs)
    }
}
