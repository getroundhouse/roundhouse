//! The worker's side of prompt delivery, scripted. It reports what a test says and hands the test each command it gets.
//! A new dial fences the previous one. Each processing watch hears which commands the test has yet to answer,
//! even when the hub reopens a chat on the same dial.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, MutexGuard};
use protocol::model::{AttachmentId, ChatId, ClientMessageId};
use protocol::worker::executions::{
    ControlId, ControlRequest, Executions, ExecutionsClient, ExecutionsService, FilePart, LiveOutput, LiveUpdate,
    PromptDelivery, SentCommand, StopRequest, WorkerEvent,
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
trait Scripted: Executions {}

/// A command as it reached the worker. The reply waits until this is dropped, and so does every later command for the
/// same chat.
#[derive(Debug)]
pub struct Commanded {
    pub chat: ChatId,
    pub command: ExecutionCommand,
    _reply: oneshot::Sender<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionCommand {
    Deliver(Box<PromptDelivery>),
    Control(Box<ControlRequest>),
    Stop(StopRequest),
}

pub struct ScriptedExecutions {
    worker: Worker,
    commands: tokio::sync::Mutex<mpsc::UnboundedReceiver<Commanded>>,
}

/// The hub's end of one connection. The worker's events outlive it.
pub struct ExecutionsLink {
    chat: Loopback,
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
    executions: HashMap<ChatId, Admitted>,
    /// It takes commands only from this one.
    connection: u64,
    says_what_it_has: bool,
}

/// What it has of one chat's commands with no outcome published.
#[derive(Default)]
struct Admitted {
    prompt: Option<ClientMessageId>,
    control: Option<ControlId>,
    stop: bool,
    /// Its stream has begun, with what it runs.
    begun: bool,
    /// The last dial on which the hub opened a processing watch.
    watched_on: Option<u64>,
    writing: LiveOutput,
}

impl Default for ScriptedExecutions {
    fn default() -> Self {
        let (commanded, commands) = mpsc::unbounded_channel();
        let state = State {
            delivery: None,
            events: publishers(),
            executions: HashMap::new(),
            connection: 0,
            says_what_it_has: true,
        };
        Self {
            worker: Worker { state: Arc::new(Mutex::new(state)), commanded, connection: 0 },
            commands: commands.into(),
        }
    }
}

impl ScriptedExecutions {
    /// # Panics
    ///
    /// If the event couldn't be kept for the hub.
    pub fn publish(&self, chat: &ChatId, event: WorkerEvent) -> Cursor {
        let published = self.worker.state.lock().report(chat, event);
        published.unwrap_or_else(|error| panic!("couldn't publish: {error}"))
    }

    /// What the chat's agent is writing when the hub next asks to watch it.
    pub fn writes(&self, chat: &ChatId, writing: LiveOutput) {
        self.worker.state.lock().executions.entry(chat.clone()).or_default().writing = writing;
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

    /// Whether the test has published anything for this chat.
    pub fn speaks_for(&self, chat: &ChatId) -> bool {
        self.worker.state.lock().executions.get(chat).is_some_and(|admitted| admitted.begun)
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
        state.executions.clear();
    }

    /// Serves these executions on a connection a test makes itself, along with the rest of what `router` serves.
    pub fn serve_on(&self, router: &mut Router) {
        ExecutionsService::register(router, Arc::new(self.next_connection()));
    }

    /// # Panics
    ///
    /// If the connection is refused.
    pub fn connect(&self) -> ExecutionsLink {
        ExecutionsLink::to(self.next_connection())
    }

    pub(crate) fn next_connection(&self) -> impl Executions + use<> {
        self.connection()
    }

    fn connection(&self) -> Worker {
        let mut state = self.worker.state.lock();
        state.connection += 1;
        Worker { connection: state.connection, ..self.worker.clone() }
    }
}

impl ExecutionsLink {
    /// Connects the test client to any implementation of the Executions service.
    ///
    /// # Panics
    ///
    /// If the connection is refused.
    pub fn to(served: impl Executions) -> Self {
        Self { chat: Loopback::to(Scripted::server(served)) }
    }

    pub fn client(&self) -> ExecutionsClient {
        ExecutionsClient::new(self.chat.client())
    }
}

fn publishers() -> Publishers {
    Publishers::new(HISTORY_BYTES, Limits::default())
}

impl State {
    fn report(&mut self, chat: &ChatId, event: WorkerEvent) -> rrpc::Result<Cursor> {
        let admitted = self.executions.entry(chat.clone()).or_default();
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
        }
        let first = !admitted.begun && matches!(event, WorkerEvent::ExecutionChanged(_));
        let published = self.events.publish(ExecutionsService::events(chat.clone()), event)?;
        // A watch can open before the test says what runs. Execution must come first.
        if first {
            admitted.begun = true;
            if admitted.watched_on == Some(self.connection) && self.says_what_it_has {
                return self.say_what_it_has(chat);
            }
        }
        Ok(published)
    }

    fn say_what_it_has(&mut self, chat: &ChatId) -> rrpc::Result<Cursor> {
        let Admitted { prompt, control, stop, .. } = &self.executions[chat];
        let outstanding = WorkerEvent::Outstanding { prompt: prompt.clone(), stop: *stop, control: control.clone() };
        self.events.publish(ExecutionsService::events(chat.clone()), outstanding)
    }

    fn open(&mut self, chat: ChatId, cx: &Context) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        if cx.incremental() {
            let admitted = self.executions.entry(chat.clone()).or_default();
            admitted.watched_on = Some(self.connection);
            if admitted.begun && self.says_what_it_has {
                self.say_what_it_has(&chat)?;
            }
        }
        self.events.open(ExecutionsService::events(chat), cx)
    }
}

impl Worker {
    /// Nothing more once another connection has taken its place.
    fn state(&self) -> rrpc::Result<MutexGuard<'_, State>> {
        let state = self.state.lock();
        if state.connection == self.connection { Ok(state) } else { Err(Error::Disconnected) }
    }

    async fn command(&self, cx: Context, chat: ChatId, command: ExecutionCommand) -> HandlerResult<()> {
        let replied = self.admit(chat, command)?;
        let _dropped = replied.await;
        cx.reply(())
    }

    fn admit(&self, chat: ChatId, command: ExecutionCommand) -> rrpc::Result<oneshot::Receiver<()>> {
        let mut state = self.state()?;
        let admitted = state.executions.entry(chat.clone()).or_default();
        match &command {
            ExecutionCommand::Deliver(delivery) => admitted.prompt = Some(delivery.id.clone()),
            ExecutionCommand::Control(request) => admitted.control = Some(request.id.clone()),
            ExecutionCommand::Stop(_) => admitted.stop = true,
        }
        let (reply, replied) = oneshot::channel();
        self.commanded.send(Commanded { chat, command, _reply: reply }).map_err(|_| Error::Unavailable)?;
        Ok(replied)
    }
}

impl Executions for Worker {
    fn events(
        &self,
        cx: Context,
        chat: ChatId,
    ) -> impl Future<Output = rrpc::Result<EventFeed<WorkerEvent, u64>>> + Send {
        std::future::ready(self.state().and_then(|mut state| state.open(chat, &cx)))
    }

    /// As it stands, with no updates. None for a chat this connection hasn't opened by reading its events.
    fn output(
        &self,
        _: Context,
        chat: ChatId,
    ) -> impl Future<Output = rrpc::Result<Feed<LiveOutput, LiveUpdate>>> + Send {
        let writing = self.state().and_then(|state| {
            let opened = state.executions.get(&chat).filter(|admitted| admitted.watched_on == Some(state.connection));
            opened.map(|admitted| admitted.writing.clone()).ok_or(Error::Unavailable)
        });
        std::future::ready(writing.map(|writing| Feed::new(writing, 0)))
    }

    fn file(
        &self,
        _: Context,
        _: ChatId,
        _: AttachmentId,
        _: u64,
    ) -> impl Future<Output = HandlerResult<FilePart>> + Send {
        std::future::ready(Err(Error::Unavailable))
    }

    async fn deliver(&self, cx: Context, chat: ChatId, delivery: PromptDelivery) -> HandlerResult<()> {
        let held = self.state()?.delivery.take();
        if let Some((notify, result)) = held {
            let _ = notify.send(());
            result.await.map_err(|_| Error::Disconnected)??;
        }
        self.command(cx, chat, ExecutionCommand::Deliver(Box::new(delivery))).await
    }

    fn stop(&self, cx: Context, chat: ChatId, request: StopRequest) -> impl Future<Output = HandlerResult<()>> + Send {
        self.command(cx, chat, ExecutionCommand::Stop(request))
    }

    fn control(
        &self,
        cx: Context,
        chat: ChatId,
        request: ControlRequest,
    ) -> impl Future<Output = HandlerResult<()>> + Send {
        self.command(cx, chat, ExecutionCommand::Control(Box::new(request)))
    }
}

/// The worker's end of the connection.
pub struct Chats<S>(pub HashMap<ChatId, S>);

impl<S> Chats<S> {
    fn chat(&self, chat: &ChatId) -> rrpc::Result<&S> {
        self.0.get(chat).ok_or(Error::Unavailable)
    }
}

impl<S: Executions> Executions for Chats<S> {
    async fn events(&self, cx: Context, chat: ChatId) -> rrpc::Result<EventFeed<WorkerEvent, u64>> {
        self.chat(&chat)?.events(cx, chat).await
    }

    async fn output(&self, cx: Context, chat: ChatId) -> rrpc::Result<Feed<LiveOutput, LiveUpdate>> {
        self.chat(&chat)?.output(cx, chat).await
    }

    async fn file(&self, cx: Context, chat: ChatId, file: AttachmentId, from: u64) -> HandlerResult<FilePart> {
        self.chat(&chat)?.file(cx, chat, file, from).await
    }

    async fn deliver(&self, cx: Context, chat: ChatId, delivery: PromptDelivery) -> HandlerResult<()> {
        self.chat(&chat)?.deliver(cx, chat, delivery).await
    }

    async fn stop(&self, cx: Context, chat: ChatId, request: StopRequest) -> HandlerResult<()> {
        self.chat(&chat)?.stop(cx, chat, request).await
    }

    async fn control(&self, cx: Context, chat: ChatId, request: ControlRequest) -> HandlerResult<()> {
        self.chat(&chat)?.control(cx, chat, request).await
    }
}
