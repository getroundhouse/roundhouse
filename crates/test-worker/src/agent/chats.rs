use std::sync::Arc;

use agents::HubToolServer;
use protocol::attachment::{Attachment, AttachmentFile};
use protocol::model::{AttachmentId, SessionId, ToolServerId};
use protocol::worker::preparation::ChatPreparation;
use protocol::worker::sessions::{
    ControlRequest, FilePart, LaunchRequest, LiveOutput, LiveUpdate, PromptDelivery, Sessions, StopRequest, WorkerEvent,
};
use rrpc::{Context, Error, EventFeed, Feed, HandlerResult};
use worker_session::{ConnectedSessions, HubSession, Launch, PreparedChat};

use super::host::ScriptedAgents;
use super::process::Launched;
use crate::handle::WorkerHandle;
use crate::sessions::SessionCommand;

/// The chats as one connection has them. A test's scripted agents run each, except those it has published events for
/// itself.
pub(crate) struct ServedChats<S> {
    pub(crate) worker: WorkerHandle,
    pub(crate) by_hand: S,
    pub(crate) scripted: Arc<ConnectedSessions>,
}

impl<S: Sessions> ServedChats<S> {
    /// `None` for a chat the test speaks for.
    fn scripted(&self, id: &SessionId, observing: bool) -> rrpc::Result<Option<HubSession>> {
        if self.worker.sessions.speaks_for(id) || self.worker.state.lock().scripted.is_none() {
            return Ok(None);
        }
        self.scripted.chat(id, observing).map(Some)
    }

    fn commanded(&self, id: &SessionId, command: SessionCommand) {
        self.worker.state.lock().commanded.push((id.clone(), command));
    }
}

impl<S: Sessions> Sessions for ServedChats<S> {
    async fn events(&self, cx: Context, session: SessionId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        match self.scripted(&session, cx.incremental())? {
            Some(chat) => chat.events(cx, session).await,
            None => self.by_hand.events(cx, session).await,
        }
    }

    async fn output(&self, cx: Context, session: SessionId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        match self.scripted(&session, false)? {
            Some(chat) => chat.output(cx, session).await,
            None => self.by_hand.output(cx, session).await,
        }
    }

    async fn file(&self, cx: Context, session: SessionId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        match self.scripted(&session, false)? {
            Some(chat) => chat.file(cx, session, file, from).await,
            None => self.by_hand.file(cx, session, file, from).await,
        }
    }

    async fn deliver(&self, cx: Context, session: SessionId, delivery: PromptDelivery) -> HandlerResult<()> {
        self.commanded(&session, SessionCommand::Deliver(Box::new(delivery.clone())));
        match self.scripted(&session, false)? {
            Some(chat) => chat.deliver(cx, session, delivery).await,
            None => self.by_hand.deliver(cx, session, delivery).await,
        }
    }

    async fn stop(&self, cx: Context, session: SessionId, request: StopRequest) -> HandlerResult<()> {
        self.commanded(&session, SessionCommand::Stop(request));
        match self.scripted(&session, false)? {
            Some(chat) => chat.stop(cx, session, request).await,
            None => self.by_hand.stop(cx, session, request).await,
        }
    }

    async fn control(&self, cx: Context, session: SessionId, request: ControlRequest) -> HandlerResult<()> {
        self.commanded(&session, SessionCommand::Control(Box::new(request.clone())));
        match self.scripted(&session, false)? {
            Some(chat) => chat.control(cx, session, request).await,
            None => self.by_hand.control(cx, session, request).await,
        }
    }
}

struct Prepared {
    worker: WorkerHandle,
    agents: ScriptedAgents,
    session: SessionId,
    chat: ChatPreparation,
}

impl WorkerHandle {
    /// Has the chat's next agent start with this.
    pub(crate) fn prepare(&self, chats: &ConnectedSessions, id: SessionId, chat: ChatPreparation) -> rrpc::Result<()> {
        let agents = {
            let mut state = self.state.lock();
            state.prepared.insert(id.clone(), chat.clone());
            state.scripted.clone()
        };
        let Some(agents) = agents else { return Ok(()) };
        chats.prepare(id.clone(), Arc::new(Prepared { worker: self.clone(), agents, session: id, chat }))
    }
}

impl PreparedChat for Prepared {
    fn launch(&self, request: LaunchRequest) -> rrpc::Result<Launch> {
        if request.selection.agent != self.chat.agent {
            return Err(Error::Conflict);
        }
        let (run, selection, agents) = (request.opening.run, request.selection.clone(), self.agents.clone());
        let links = self.worker.links.clone();
        let spec = self.chat.launch.clone().map(|inputs| inputs.spec(self.session.clone(), request));
        Ok(Launch::new(run, selection.clone(), move |output, gone| {
            Box::pin(async move {
                let spec = spec.map_err(agents::AgentError::Failed)?;
                Ok(agents.start(Launched { spec, selection, links, output, gone }))
            })
        }))
    }

    fn files(&self, files: Vec<Attachment>) -> rrpc::Result<Vec<AttachmentFile>> {
        let placed = |file: Attachment| self.chat.files.iter().find(|placed| placed.attachment.id == file.id).cloned();
        files.into_iter().map(|file| placed(file).ok_or(Error::Conflict)).collect()
    }

    fn tool_servers(&self, _: &[ToolServerId]) -> rrpc::Result<Vec<HubToolServer>> {
        Ok(Vec::new())
    }
}
