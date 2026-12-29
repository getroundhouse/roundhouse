//! The worker's side of prompt delivery, scripted. It reports what a test says and hands the test each command it gets.
//! It decides nothing, so a test that gives no answer sees the hub wait for one. All it adds is what a worker owes each
//! new connection: it takes no more from the last, and says which commands the test has yet to answer.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, MutexGuard};
use protocol::model::{AttachmentId, ClientMessageId, SessionId};
use protocol::worker::sessions::{
    ControlId, ControlOutcome, ControlRequest, FilePart, LiveOutput, LiveUpdate, PromptDelivery, SentCommand, Sessions,
    SessionsClient, SessionsService, StopRequest, WorkerEvent,
};
use protocol::worker::v7::{INITIAL_READ, RPC_TIMEOUT, WorkerV7};
use rrpc::{Context, Cursor, Error, EventFeed, Feed, HandlerResult, Router};
use rrpc_runtime::{Limits, Publishers};
use tokio::sync::{mpsc, oneshot};

use crate::Loopback;

/// More than a test publishes to one chat.
const HISTORY_BYTES: usize = 1 << 20;

#[rrpc::protocol(
    profile = WorkerV7,
    caller = rrpc::Side::Responder,
    subscription_open_timeout = RPC_TIMEOUT,
    subscription_read_timeout = INITIAL_READ,
)]
trait Scripted: Sessions {}

/// A command as it reached the worker. The reply waits until this is dropped, and so does every later command for the
/// same chat.
#[derive(Debug)]
pub struct Commanded {
    pub session: SessionId,
    pub command: SessionCommand,
    _reply: Option<oneshot::Sender<()>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionCommand {
    Deliver(Box<PromptDelivery>),
    Control(Box<ControlRequest>),
    Stop(StopRequest),
}

pub struct ScriptedSessions {
    worker: Worker,
    commands: tokio::sync::Mutex<mpsc::UnboundedReceiver<Commanded>>,
}

/// The hub's end of one connection. The worker's events outlive it.
pub struct SessionsLink {
    session: Loopback,
}

#[derive(Clone)]
struct Worker {
    state: Arc<Mutex<State>>,
    commanded: mpsc::UnboundedSender<Commanded>,
    connection: u64,
}

type Admission = (oneshot::Sender<()>, oneshot::Receiver<rrpc::Result<()>>);

struct State {
    delivery: Option<Admission>,
    events: Publishers,
    sessions: HashMap<SessionId, Admitted>,
    /// It takes commands only from this one.
    connection: u64,
    says_what_it_has: bool,
    agrees: bool,
}

/// What it has of one chat's commands with no outcome published.
#[derive(Default)]
struct Admitted {
    prompt: Option<ClientMessageId>,
    control: Option<ControlId>,
    stop: bool,
    /// Its stream has begun, with what it runs.
    begun: bool,
    /// The last connection to have opened the stream.
    connection: u64,
    /// That one has yet to hear what the worker still has.
    owed: bool,
    writing: LiveOutput,
}

impl Default for ScriptedSessions {
    fn default() -> Self {
        let (commanded, commands) = mpsc::unbounded_channel();
        let state = State {
            delivery: None,
            events: publishers(),
            sessions: HashMap::new(),
            connection: 0,
            says_what_it_has: true,
            agrees: false,
        };
        Self {
            worker: Worker { state: Arc::new(Mutex::new(state)), commanded, connection: 0 },
            commands: commands.into(),
        }
    }
}

impl ScriptedSessions {
    /// # Panics
    ///
    /// If the event couldn't be kept for the hub.
    pub fn publish(&self, session: &SessionId, event: WorkerEvent) -> Cursor {
        let published = self.worker.state.lock().report(session, event);
        published.unwrap_or_else(|error| panic!("couldn't publish: {error}"))
    }

    /// What the chat's agent is writing when the hub next asks to watch it.
    pub fn writes(&self, session: &SessionId, writing: LiveOutput) {
        self.worker.state.lock().sessions.entry(session.clone()).or_default().writing = writing;
    }

    /// Holds the next prompt before admission until the test accepts or refuses it.
    pub fn hold_delivery(&self) -> (oneshot::Receiver<()>, oneshot::Sender<rrpc::Result<()>>) {
        let (notify, arrived) = oneshot::channel();
        let (reply, result) = oneshot::channel();
        self.worker.state.lock().delivery = Some((notify, result));
        (arrived, reply)
    }

    /// Leaves every [`WorkerEvent::Outstanding`] from now on to the test.
    pub fn say_nothing_of_what_it_has(&self) {
        self.worker.state.lock().says_what_it_has = false;
    }

    /// Replies to every command from now on as it arrives, for a test that answers none. The agent agrees to whatever
    /// it's asked and does nothing.
    pub fn agree_to_all(&self) {
        self.worker.state.lock().agrees = true;
    }

    /// Whether the test has published anything for this chat.
    pub fn speaks_for(&self, session: &SessionId) -> bool {
        self.worker.state.lock().sessions.get(session).is_some_and(|admitted| admitted.begun)
    }

    /// Once the hub has recorded everything published so far.
    ///
    /// # Panics
    ///
    /// If the worker restarted meanwhile.
    pub async fn recorded(&self) {
        let events = self.worker.state.lock().events.clone();
        events.flush().await.unwrap_or_else(|error| panic!("the hub never recorded it all: {error}"));
    }

    /// The next command, in the order they arrived.
    ///
    /// # Panics
    ///
    /// If none can arrive any more.
    pub async fn commanded(&self) -> Commanded {
        let Some(commanded) = self.commands.lock().await.recv().await else { panic!("the worker is gone") };
        commanded
    }

    /// Loses every event and command, as a worker that starts again does. Links made before still reach the old one.
    pub fn restart(&self) {
        let mut state = self.worker.state.lock();
        state.events = publishers();
        state.sessions.clear();
    }

    /// Serves these sessions on a connection a test makes itself, along with the rest of what `router` serves.
    pub fn serve_on(&self, router: &mut Router) {
        SessionsService::register(router, Arc::new(self.next_connection()));
    }

    /// # Panics
    ///
    /// If the connection is refused.
    pub fn connect(&self) -> SessionsLink {
        SessionsLink::to(self.next_connection())
    }

    pub(crate) fn next_connection(&self) -> impl Sessions + use<> {
        self.connection()
    }

    fn connection(&self) -> Worker {
        let mut state = self.worker.state.lock();
        state.connection += 1;
        Worker { connection: state.connection, ..self.worker.clone() }
    }
}

impl SessionsLink {
    /// Connects the test client to any implementation of the Sessions service.
    ///
    /// # Panics
    ///
    /// If the connection is refused.
    pub fn to(served: impl Sessions) -> Self {
        Self { session: Loopback::to(Scripted::server(served)) }
    }

    pub fn client(&self) -> SessionsClient {
        SessionsClient::new(self.session.client())
    }
}

fn publishers() -> Publishers {
    Publishers::new(HISTORY_BYTES, Limits::default())
}

impl State {
    fn report(&mut self, session: &SessionId, event: WorkerEvent) -> rrpc::Result<Cursor> {
        let admitted = self.sessions.entry(session.clone()).or_default();
        match event.answers() {
            Some(SentCommand::Deliver(prompt)) => {
                admitted.prompt.take_if(|admitted| admitted == prompt);
            }
            Some(SentCommand::Control(control)) => {
                admitted.control.take_if(|admitted| *admitted == control);
            }
            Some(SentCommand::Stop) => admitted.stop = false,
            None => {}
        }
        if event == WorkerEvent::Stopped {
            admitted.prompt = None;
        } else if matches!(event, WorkerEvent::ExecutionChanged(_)) {
            admitted.begun = true;
        }
        let owed = admitted.begun && std::mem::take(&mut admitted.owed);
        let published = self.events.publish(SessionsService::events(session.clone()), event)?;
        if owed { self.say_what_it_has(session) } else { Ok(published) }
    }

    fn say_what_it_has(&mut self, session: &SessionId) -> rrpc::Result<Cursor> {
        let Admitted { prompt, control, stop, .. } = &self.sessions[session];
        let outstanding = WorkerEvent::Outstanding { prompt: prompt.clone(), stop: *stop, control: control.clone() };
        self.events.publish(SessionsService::events(session.clone()), outstanding)
    }

    fn open(&mut self, session: SessionId, cx: &Context) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        let admitted = self.sessions.entry(session.clone()).or_default();
        if admitted.connection != self.connection {
            admitted.connection = self.connection;
            admitted.owed = self.says_what_it_has;
        }
        if admitted.begun && std::mem::take(&mut admitted.owed) {
            self.say_what_it_has(&session)?;
        }
        self.events.open(SessionsService::events(session), cx)
    }
}

impl Worker {
    /// Nothing more once another connection has taken its place.
    fn state(&self) -> rrpc::Result<MutexGuard<'_, State>> {
        let state = self.state.lock();
        if state.connection == self.connection { Ok(state) } else { Err(Error::Disconnected) }
    }

    async fn command(&self, cx: Context, session: SessionId, command: SessionCommand) -> HandlerResult<()> {
        let replied = self.admit(session, command)?;
        let _dropped = replied.await;
        cx.reply(())
    }

    fn admit(&self, session: SessionId, command: SessionCommand) -> rrpc::Result<oneshot::Receiver<()>> {
        let mut state = self.state()?;
        let admitted = state.sessions.entry(session.clone()).or_default();
        match &command {
            SessionCommand::Deliver(delivery) => admitted.prompt = Some(delivery.id.clone()),
            SessionCommand::Control(request) => admitted.control = Some(request.id.clone()),
            SessionCommand::Stop(_) => admitted.stop = true,
        }
        if state.agrees
            && let SessionCommand::Control(request) = &command
        {
            let ControlRequest { id, run, control, without_secrets, .. } = (**request).clone();
            let control = without_secrets.or(control);
            state
                .report(&session, WorkerEvent::ControlCompleted { id, run, control, outcome: ControlOutcome::Done })?;
        }
        let (reply, replied) = oneshot::channel();
        let reply = (!state.agrees).then_some(reply);
        self.commanded.send(Commanded { session, command, _reply: reply }).map_err(|_| Error::Unavailable)?;
        Ok(replied)
    }
}

impl Sessions for Worker {
    fn events(
        &self,
        cx: Context,
        session: SessionId,
    ) -> impl Future<Output = rrpc::Result<EventFeed<WorkerEvent, u64>>> + Send {
        std::future::ready(self.state().and_then(|mut state| state.open(session, &cx)))
    }

    /// As it stands, with no updates. None for a chat this connection hasn't opened by reading its events.
    fn output(
        &self,
        _: Context,
        session: SessionId,
    ) -> impl Future<Output = rrpc::Result<Feed<LiveOutput, LiveUpdate>>> + Send {
        let writing = self.state().and_then(|state| {
            let opened = state.sessions.get(&session).filter(|admitted| admitted.connection == state.connection);
            opened.map(|admitted| admitted.writing.clone()).ok_or(Error::Unavailable)
        });
        std::future::ready(writing.map(|writing| Feed::new(writing, 0)))
    }

    fn file(
        &self,
        _: Context,
        _: SessionId,
        _: AttachmentId,
        _: u64,
    ) -> impl Future<Output = HandlerResult<FilePart>> + Send {
        std::future::ready(Err(Error::Unavailable))
    }

    async fn deliver(&self, cx: Context, session: SessionId, delivery: PromptDelivery) -> HandlerResult<()> {
        let held = self.state()?.delivery.take();
        if let Some((notify, result)) = held {
            let _ = notify.send(());
            result.await.map_err(|_| Error::Disconnected)??;
        }
        self.command(cx, session, SessionCommand::Deliver(Box::new(delivery))).await
    }

    fn stop(
        &self,
        cx: Context,
        session: SessionId,
        request: StopRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        self.command(cx, session, SessionCommand::Stop(request))
    }

    fn control(
        &self,
        cx: Context,
        session: SessionId,
        request: ControlRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        self.command(cx, session, SessionCommand::Control(Box::new(request)))
    }
}

/// The worker's end of the connection.
pub struct Chats<S>(pub HashMap<SessionId, S>);

impl<S> Chats<S> {
    fn chat(&self, session: &SessionId) -> rrpc::Result<&S> {
        self.0.get(session).ok_or(Error::Unavailable)
    }
}

impl<S: Sessions> Sessions for Chats<S> {
    async fn events(&self, cx: Context, session: SessionId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        self.chat(&session)?.events(cx, session).await
    }

    async fn output(&self, cx: Context, session: SessionId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        self.chat(&session)?.output(cx, session).await
    }

    async fn file(&self, cx: Context, session: SessionId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        self.chat(&session)?.file(cx, session, file, from).await
    }

    async fn deliver(&self, cx: Context, session: SessionId, delivery: PromptDelivery) -> HandlerResult<()> {
        self.chat(&session)?.deliver(cx, session, delivery).await
    }

    async fn stop(&self, cx: Context, session: SessionId, request: StopRequest) -> HandlerResult<()> {
        self.chat(&session)?.stop(cx, session, request).await
    }

    async fn control(&self, cx: Context, session: SessionId, request: ControlRequest) -> HandlerResult<()> {
        self.chat(&session)?.control(cx, session, request).await
    }
}
