use std::future::ready;
use std::sync::Arc;

use agents::{AgentOutput, Handoff};
use protocol::attachment::{Attachment, AttachmentFile, NewAttachment};
use protocol::capability::{Control, Keeper, Report};
use protocol::event::EventBody;
use protocol::model::{AttachmentId, RunId, SessionId};
use protocol::prompt::Prompt;
use protocol::worker::sessions::{
    ControlRequest, FilePart, Intent, LaunchRequest, LiveOutput, LiveUpdate, OpenedConversation, Opening,
    PromptDelivery, Said, Sessions, StopRequest, WorkerEvent,
};
use rrpc::{Context, Error, EventFeed, Feed, HandlerResult};
use tracing::warn;

use super::lane::Takes;
use super::reports::Reports;
use super::{Asked, Connection, Delivery, Fact, Launching, NotAdmitted, PreparedChat, Question, Session};

/// One session, served to whichever connection the hub made last.
pub struct ServedSession {
    id: SessionId,
    session: Session,
    stream: Arc<Reports>,
}

impl ServedSession {
    pub fn open(id: SessionId) -> Self {
        let lane = super::lane::Lane::new();
        let stream = Arc::new(Reports::new(id.clone(), Arc::clone(&lane)));
        let reports = stream.clone();
        let session = Session::start(lane, move |fact, gap| report(&reports, fact, gap));
        Self { id, session, stream }
    }

    /// Takes the session over from any earlier connection.
    #[cfg(any(test, feature = "testing"))]
    pub fn connect(&self, chat: impl PreparedChat + 'static) -> HubSession {
        self.serving(Some(Arc::new(chat)))
    }

    pub(super) fn serving(&self, chat: Option<Arc<dyn PreparedChat>>) -> HubSession {
        let (connection, stream) = (self.session.connect(), Arc::clone(&self.stream));
        HubSession { id: self.id.clone(), connection, stream, chat }
    }

    /// Takes only a Stop from every connection from now on, which it answers even once its agent has gone. Those it has
    /// admitted still finish, and then its agent is ended. Only for a worker that's stopping for good, since a closed
    /// session never opens again. The hub can still connect to read its events.
    pub fn close(&self) {
        self.session.stop_admitting();
    }

    pub(super) fn takes_only(&self, takes: Takes) {
        self.session.takes_only(takes);
    }

    pub(super) fn id(&self) -> &SessionId {
        &self.id
    }

    /// Resolves once the session is closed and its agent has exited, or an error says that nothing saw it exit.
    pub(super) async fn exited(&self) -> Result<(), String> {
        self.session.ended().await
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
pub struct HubSession {
    id: SessionId,
    connection: Connection,
    stream: Arc<Reports>,
    /// `None` until the hub has prepared it. It can still be read and stopped.
    chat: Option<Arc<dyn PreparedChat>>,
}

impl HubSession {
    pub(super) fn prepared_with(&self, chat: Option<Arc<dyn PreparedChat>>) -> Self {
        Self { chat, ..self.clone() }
    }

    fn check(&self, session: &SessionId) -> rrpc::Result<()> {
        if *session == self.id { Ok(()) } else { Err(Error::Unavailable) }
    }

    fn admit(&self, delivery: PromptDelivery) -> rrpc::Result<()> {
        // Leave room to name this prompt in the final reports even if the output fills the stream.
        if delivery.id.as_str().len() > protocol::worker::sessions::MAX_PROMPT_ID_BYTES {
            return Err(Error::TooLarge);
        }
        let chat = self.chat.as_ref().ok_or(Error::Unavailable)?;
        let PromptDelivery { id, mut prompt, intent, opening, compaction, context } = delivery;
        let selection = *prompt.selection.clone().ok_or(Error::Malformed)?;
        let launch = launching(chat.as_ref(), LaunchRequest { selection, opening })?;
        let files = chat.files(std::mem::take(&mut prompt.files))?;
        let handoff = Handoff { id, prompt: handed_over(prompt, files, intent), context };
        self.connection.deliver(Delivery { handoff, compaction, launch }).map_err(refusal)
    }

    fn admit_control(&self, request: ControlRequest) -> rrpc::Result<()> {
        if request.id.as_str().len() > protocol::worker::sessions::MAX_PROMPT_ID_BYTES {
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

impl Sessions for HubSession {
    fn events(
        &self,
        cx: Context,
        session: SessionId,
    ) -> impl Future<Output = rrpc::Result<EventFeed<WorkerEvent, u64>>> + Send {
        ready(self.check(&session).and_then(|()| self.stream.open(self.connection.number(), &cx)))
    }

    fn output(
        &self,
        cx: Context,
        session: SessionId,
    ) -> impl Future<Output = rrpc::Result<Feed<LiveOutput, LiveUpdate>>> + Send {
        ready(self.check(&session).map(|()| self.stream.live.open(&cx)))
    }

    fn file(
        &self,
        cx: Context,
        session: SessionId,
        file: AttachmentId,
        from: u64,
    ) -> impl Future<Output = HandlerResult<FilePart>> + Send {
        ready(self.check(&session).and_then(|()| cx.reply(self.stream.files.lock().part(&file, from))))
    }

    fn deliver(
        &self,
        cx: Context,
        session: SessionId,
        delivery: PromptDelivery,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(self.check(&session).and_then(|()| self.admit(delivery)).and_then(|()| cx.reply(())))
    }

    fn control(
        &self,
        cx: Context,
        session: SessionId,
        request: ControlRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(self.check(&session).and_then(|()| self.admit_control(request)).and_then(|()| cx.reply(())))
    }

    fn stop(
        &self,
        cx: Context,
        session: SessionId,
        request: StopRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        let stopped = self.check(&session).and_then(|()| self.connection.request_stop(request).map_err(refusal));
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
            warn!(name: "session.prompt_unsettled", %prompt, %run, cause, "An agent didn't say if it took a prompt");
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
            Keeper::Log | Keeper::Session | Keeper::Account => WorkerEvent::Reported { run, report: Box::new(report) },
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
    let EventBody::AgentInit { launch_only, recovered, agent_session_id, model, cwd, mode, agent_version } = body
    else {
        return None;
    };
    Some(OpenedConversation {
        id: agent_session_id.clone(),
        launch_only: *launch_only,
        recovered: *recovered,
        model: model.clone(),
        cwd: cwd.clone(),
        mode: *mode,
        agent_version: agent_version.clone(),
    })
}

/// Whether it waits for its own turn is `intent`'s alone to say, whatever the prompt was saved with.
pub(super) fn handed_over(
    prompt: Prompt<Attachment>,
    files: Vec<AttachmentFile>,
    intent: Intent,
) -> Prompt<AttachmentFile> {
    let Prompt { selection, text, files: _, spoken, separate_turn: _ } = prompt;
    let separate_turn = match intent {
        Intent::Immediate => false,
        Intent::SeparateTurn => true,
    };
    Prompt { selection, text, files, spoken, separate_turn }
}

fn refusal(why: NotAdmitted) -> Error {
    match why {
        NotAdmitted::Superseded => Error::Disconnected,
        NotAdmitted::Busy => Error::Conflict,
        NotAdmitted::Closed => Error::Unavailable,
    }
}
