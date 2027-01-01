use std::sync::Arc;

use agent_interface::{AgentError, HubToolServer};
use protocol::attachment::{Attachment, AttachmentFile};
use protocol::model::{AttachmentId, ChatId, ToolServerId};
use protocol::worker::executions::{
    ControlRequest, Executions, FilePart, LaunchRequest, LiveOutput, LiveUpdate, PromptDelivery, StopRequest,
    WorkerEvent,
};
use protocol::worker::preparation::ChatPreparation;
use rrpc::{Context, Error, EventFeed, Feed, HandlerResult};
use worker_execution::{ConnectedExecutions, HubExecution, Launch, PreparedChat};

use super::host::ScriptedAgents;
use super::process::Launched;
use crate::executions::ExecutionCommand;
use crate::handle::WorkerHandle;

/// The chats as one connection has them. A test's scripted agents run each, except those it has published events for
/// itself.
pub(crate) struct ServedChats<S> {
    pub(crate) worker: WorkerHandle,
    pub(crate) by_hand: S,
    pub(crate) scripted: Arc<ConnectedExecutions>,
}

impl<S: Executions> ServedChats<S> {
    /// `None` for a chat the test speaks for.
    fn scripted(&self, id: &ChatId, observing: bool) -> rrpc::Result<Option<HubExecution>> {
        if self.worker.executions.speaks_for(id) || self.worker.state.lock().scripted.is_none() {
            return Ok(None);
        }
        self.scripted.chat(id, observing).map(Some)
    }

    fn commanded(&self, id: &ChatId, command: ExecutionCommand) {
        self.worker.state.lock().commanded.push((id.clone(), command));
    }
}

impl<S: Executions> Executions for ServedChats<S> {
    async fn events(&self, cx: Context, chat: ChatId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        match self.scripted(&chat, cx.incremental())? {
            Some(execution) => execution.events(cx, chat).await,
            None => self.by_hand.events(cx, chat).await,
        }
    }

    async fn output(&self, cx: Context, chat: ChatId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        match self.scripted(&chat, false)? {
            Some(execution) => execution.output(cx, chat).await,
            None => self.by_hand.output(cx, chat).await,
        }
    }

    async fn file(&self, cx: Context, chat: ChatId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        match self.scripted(&chat, false)? {
            Some(execution) => execution.file(cx, chat, file, from).await,
            None => self.by_hand.file(cx, chat, file, from).await,
        }
    }

    async fn deliver(&self, cx: Context, chat: ChatId, delivery: PromptDelivery) -> HandlerResult<()> {
        self.commanded(&chat, ExecutionCommand::Deliver(Box::new(delivery.clone())));
        match self.scripted(&chat, false)? {
            Some(execution) => execution.deliver(cx, chat, delivery).await,
            None => self.by_hand.deliver(cx, chat, delivery).await,
        }
    }

    async fn stop(&self, cx: Context, chat: ChatId, request: StopRequest) -> HandlerResult<()> {
        self.commanded(&chat, ExecutionCommand::Stop(request));
        match self.scripted(&chat, false)? {
            Some(execution) => execution.stop(cx, chat, request).await,
            None => self.by_hand.stop(cx, chat, request).await,
        }
    }

    async fn control(&self, cx: Context, chat: ChatId, request: ControlRequest) -> HandlerResult<()> {
        self.commanded(&chat, ExecutionCommand::Control(Box::new(request.clone())));
        match self.scripted(&chat, false)? {
            Some(execution) => execution.control(cx, chat, request).await,
            None => self.by_hand.control(cx, chat, request).await,
        }
    }
}

struct Prepared {
    worker: WorkerHandle,
    agents: ScriptedAgents,
    id: ChatId,
    chat: ChatPreparation,
}

impl WorkerHandle {
    /// Has the chat's next agent start with this.
    pub(crate) fn prepare(&self, chats: &ConnectedExecutions, id: ChatId, chat: ChatPreparation) -> rrpc::Result<()> {
        let agents = {
            let mut state = self.state.lock();
            state.prepared.insert(id.clone(), chat.clone());
            state.scripted.clone()
        };
        let Some(agents) = agents else { return Ok(()) };
        chats.prepare(id.clone(), Arc::new(Prepared { worker: self.clone(), agents, id, chat }))
    }
}

impl PreparedChat for Prepared {
    fn launch(&self, request: LaunchRequest) -> rrpc::Result<Launch> {
        if request.selection.agent != self.chat.agent {
            return Err(Error::Conflict);
        }
        let (run, selection, agents) = (request.opening.run, request.selection.clone(), self.agents.clone());
        let links = self.worker.links.clone();
        let spec = self.chat.launch.clone().map(|inputs| inputs.spec(self.id.clone(), request));
        Ok(Launch::new(run, selection.clone(), move |output, gone, observed| {
            Box::pin(async move {
                let spec = spec.map_err(AgentError::Failed)?;
                Ok(agents.start(Launched { observed, spec, selection, links, output, gone }))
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
