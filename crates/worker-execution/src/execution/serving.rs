use std::future::ready;
use std::sync::Arc;

use agent_interface::{AgentOutput, Handoff};
use protocol::attachment::NewAttachment;
use protocol::capability::{Control, Keeper, Report};
use protocol::event::EventBody;
use protocol::model::{AttachmentId, ChatId, RunId};
use protocol::worker::executions::{
    ControlRequest, Executions, FilePart, LaunchRequest, LiveOutput, LiveUpdate, OpenedConversation, Opening,
    PromptDelivery, Said, StopRequest, WorkerEvent,
};
use rrpc::{Context, Error, EventFeed, Feed, HandlerResult};
use tracing::warn;

use super::lane::Takes;
use super::reports::Reports;
use super::{Asked, Connection, Delivery, ExecutionOwner, Fact, Launching, NotAdmitted, PreparedChat, Question};

/// One chat, served to whichever connection the hub made last.
pub struct ServedExecution {
    id: ChatId,
    owner: ExecutionOwner,
    stream: Arc<Reports>,
}

impl ServedExecution {
    pub fn open(id: ChatId) -> Self {
        let lane = super::lane::Lane::new();
        let stream = Arc::new(Reports::new(id.clone(), Arc::clone(&lane)));
        let reports = stream.clone();
        let owner = ExecutionOwner::start(lane, move |fact, gap| report(&reports, fact, gap));
        Self { id, owner, stream }
    }

    /// Takes the chat over from any earlier connection.
    #[cfg(any(test, feature = "testing"))]
    pub fn connect(&self, chat: impl PreparedChat + 'static) -> HubExecution {
        self.serving(Some(Arc::new(chat)))
    }

    pub(super) fn serving(&self, chat: Option<Arc<dyn PreparedChat>>) -> HubExecution {
        let (connection, stream) = (self.owner.connect(), Arc::clone(&self.stream));
        HubExecution { id: self.id.clone(), connection, stream, chat }
    }

    /// Takes only a Stop from every connection from now on, which it answers even once its agent has gone. Those it has
    /// admitted still finish, and then its agent is ended. Only for a worker that's stopping for good, since an ended
    /// execution never opens again. The hub can still connect to read its events.
    pub fn close(&self) {
        self.owner.stop_admitting();
    }

    pub(super) fn takes_only(&self, takes: Takes) {
        self.owner.takes_only(takes);
    }

    pub(super) fn id(&self) -> &ChatId {
        &self.id
    }

    /// Resolves once the execution is closed and its agent has exited, or an error says that nothing saw it exit.
    pub(super) async fn exited(&self) -> Result<(), String> {
        self.owner.ended().await
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) async fn flushed(&self) -> rrpc::Result<()> {
        self.stream.flush().await
    }

    /// Wait for the final publication before capturing the cursor that the hub has to acknowledge.
    pub(super) async fn recorded(&self) -> rrpc::Result<()> {
        let _exit = self.exited().await;
        self.stream.flush().await
    }
}

#[derive(Clone)]
pub struct HubExecution {
    id: ChatId,
    connection: Connection,
    stream: Arc<Reports>,
    /// `None` until the hub has prepared it. It can still be read and stopped.
    chat: Option<Arc<dyn PreparedChat>>,
}

impl HubExecution {
    pub(super) fn prepared_with(&self, chat: Option<Arc<dyn PreparedChat>>) -> Self {
        Self { chat, ..self.clone() }
    }

    fn check(&self, chat: &ChatId) -> rrpc::Result<()> {
        if *chat == self.id { Ok(()) } else { Err(Error::Unavailable) }
    }

    fn admit(&self, delivery: PromptDelivery) -> rrpc::Result<()> {
        // Leave room to name this prompt in the final reports even if the output fills the stream.
        if delivery.id.as_str().len() > protocol::worker::executions::MAX_PROMPT_ID_BYTES {
            return Err(Error::TooLarge);
        }
        let chat = self.chat.as_ref().ok_or(Error::Unavailable)?;
        let PromptDelivery { id, mut prompt, intent, opening, compaction, context } = delivery;
        let selection = *prompt.selection.clone().ok_or(Error::Malformed)?;
        let launch = launching(chat.as_ref(), LaunchRequest { selection, opening })?;
        let files = chat.files(std::mem::take(&mut prompt.files))?;
        let handoff = Handoff { id, prompt: prompt.with_files(files), intent, context };
        self.connection.deliver(Delivery { handoff, compaction, launch }).map_err(refusal)
    }

    fn admit_control(&self, request: ControlRequest) -> rrpc::Result<()> {
        if request.id.as_str().len() > protocol::worker::executions::MAX_PROMPT_ID_BYTES {
            return Err(Error::TooLarge);
        }
        let ControlRequest { id, run, launch, control, without_secrets } = request;
        let chat = || self.chat.as_deref().ok_or(Error::Unavailable);
        let launch = launch.map(|request| launching(chat()?, request)).transpose()?;
        let repeated = without_secrets.or_else(|| control.clone());
        let question = control.map(|control| {
            let mut tool_servers = None;
            if let Control::SetToolServers { servers } = control.as_ref() {
                tool_servers = Some(chat()?.tool_servers(servers)?);
            }
            rrpc::Result::Ok(Question { control, tool_servers })
        });
        self.connection.control(Asked { id, run, launch, question: question.transpose()?, repeated }).map_err(refusal)
    }
}

impl Executions for HubExecution {
    fn events(
        &self,
        cx: Context,
        chat: ChatId,
    ) -> impl Future<Output = rrpc::Result<EventFeed<WorkerEvent, u64>>> + Send {
        ready(self.check(&chat).and_then(|()| self.stream.open(self.connection.number(), &cx)))
    }

    fn output(
        &self,
        cx: Context,
        chat: ChatId,
    ) -> impl Future<Output = rrpc::Result<Feed<LiveOutput, LiveUpdate>>> + Send {
        ready(self.check(&chat).map(|()| self.stream.live.open(&cx)))
    }

    fn file(
        &self,
        cx: Context,
        chat: ChatId,
        file: AttachmentId,
        from: u64,
    ) -> impl Future<Output = HandlerResult<FilePart>> + Send {
        ready(self.check(&chat).and_then(|()| cx.reply(self.stream.files.lock().part(&file, from))))
    }

    fn deliver(
        &self,
        cx: Context,
        chat: ChatId,
        delivery: PromptDelivery,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(self.check(&chat).and_then(|()| self.admit(delivery)).and_then(|()| cx.reply(())))
    }

    fn control(
        &self,
        cx: Context,
        chat: ChatId,
        request: ControlRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(self.check(&chat).and_then(|()| self.admit_control(request)).and_then(|()| cx.reply(())))
    }

    fn stop(&self, cx: Context, chat: ChatId, request: StopRequest) -> impl Future<Output = HandlerResult<()>> + Send {
        let stopped = self.check(&chat).and_then(|()| self.connection.request_stop(request).map_err(refusal));
        ready(stopped.and_then(|()| cx.reply(())))
    }
}

fn launching(chat: &dyn PreparedChat, request: LaunchRequest) -> rrpc::Result<Launching> {
    let Opening { mode, interaction, .. } = request.opening;
    Ok(Launching { launch: chat.launch(request)?, mode, interaction })
}

/// Returns whether to end the run.
fn report(reports: &Reports, fact: Fact, gap: bool) -> bool {
    let (event, files) = match fact {
        Fact::Event(event) => (event, Vec::new()),
        Fact::PromptUnsettled { prompt, run, cause } => {
            warn!(name: "execution.prompt_unsettled", %prompt, %run, cause, "An agent didn't say if it took a prompt");
            return false;
        }
        Fact::Live { run, change } => {
            reports.live.changed(run, change);
            return false;
        }
        Fact::Said { run, output } => match said(run, *output) {
            Some(said) => said,
            None => return false,
        },
    };
    reports.publish(event, files, gap)
}

/// `None` for what isn't for the hub, or what it hears of another way.
fn said(run: RunId, output: AgentOutput) -> Option<(WorkerEvent, Vec<NewAttachment>)> {
    let event = match output {
        // The hub records the prompt and how delivery ended.
        AgentOutput::Event {
            body:
                EventBody::UserPrompt { .. }
                | EventBody::PromptTaken { .. }
                | EventBody::PromptDropped { .. }
                | EventBody::CompactionAsked { .. },
            ..
        } => return None,
        AgentOutput::Event { body, timing, raw, attachments } => {
            if let Some(opened) = opened(&body) {
                return Some((WorkerEvent::ConversationOpened { run, opened: Box::new(opened) }, Vec::new()));
            }
            let said = Box::new(Said { body, timing, raw, files: Vec::new() });
            return Some((WorkerEvent::Said { run, said }, attachments));
        }
        AgentOutput::Report(Report::Goal { goal }) => WorkerEvent::GoalChanged { run, goal: goal.map(Box::new) },
        AgentOutput::Report(report) => match report.keeper() {
            Keeper::Log | Keeper::Chat | Keeper::Account => WorkerEvent::Reported { run, report: Box::new(report) },
            // The hub keeps none of these.
            Keeper::Shown | Keeper::Answer => return None,
        },
        AgentOutput::Delta(_) | AgentOutput::Retrying(_) | AgentOutput::Execution(_) | AgentOutput::Exited { .. } => {
            return None;
        }
    };
    Some((event, Vec::new()))
}

/// `None` for anything but an `AgentInit`.
fn opened(body: &EventBody) -> Option<OpenedConversation> {
    let EventBody::AgentInit { launch_only, recovered, agent_conversation_id, model, cwd, mode, agent_version } = body
    else {
        return None;
    };
    Some(OpenedConversation {
        id: agent_conversation_id.clone(),
        launch_only: *launch_only,
        recovered: *recovered,
        model: model.clone(),
        cwd: cwd.clone(),
        mode: *mode,
        agent_version: agent_version.clone(),
    })
}

fn refusal(why: NotAdmitted) -> Error {
    match why {
        NotAdmitted::Superseded => Error::Disconnected,
        NotAdmitted::Busy => Error::Conflict,
        NotAdmitted::Closed => Error::Unavailable,
    }
}
