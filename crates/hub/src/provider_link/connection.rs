use std::io;
use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::dialing::WorkerTicket;
use protocol::model::{HubId, InstanceId};
use protocol::provider::{
    ANSWERED_WITHIN, Create, Destroy, EndWorker, Hello, HelloReply, KillWorker, List, MakeBaseImage, ProviderCall,
    ProviderEvent, ProviderFrame, ProviderOutcome, ProviderRequest, ProviderResponse, Reply, Request, Start,
    WorkerLiveness, WorkerState,
};
use protocol::{Build, frame};
use providers::{Capabilities, Instance, Provider, ProviderError, Size, WorkerBuilds, WorkerEnvironment};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tracing::{info, warn};

use crate::calls::{Calls, NotSent};
use crate::child_process::{ChildProcess, Spawned, Stderr};
use crate::frames::FrameReader;
use crate::machine_environment::MachineEnvironment;
use crate::published_workers::PublishedWorkers;
use crate::{child_process, versions};

/// How long an adapter gets to exit once its stdin closes.
pub(crate) const ADAPTER_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub(crate) struct AdapterCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// An adapter in a test has no process.
pub(crate) struct Opened {
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Box<dyn AsyncWrite + Send + Unpin>,
    pub process: Option<ChildProcess>,
}

/// A process for real, and something in-process in tests.
pub(crate) type Open = Box<dyn Fn() -> io::Result<Opened> + Send + Sync>;

pub(crate) struct AdapterProvider {
    pub(super) name: String,
    pub(super) hub_id: HubId,
    pub(super) build: Build,
    pub(super) hello_within: Duration,
    pub(super) open: Open,
    pub(super) capabilities: Mutex<Capabilities>,
    pub(super) environment: Mutex<WorkerEnvironment>,
    pub(super) connection: AsyncMutex<Option<Arc<Connection>>>,
    /// Set once the hub is shutting down, which gives up on a hello in flight and starts no more adapters.
    pub(super) shut: watch::Sender<bool>,
    /// Shared by every adapter, so a record is read once for the hub.
    pub(super) published: Arc<PublishedWorkers>,
}

impl AdapterProvider {
    /// Its adapter starts when it's first asked something, or told to say hello.
    pub(crate) fn new(
        name: String,
        hub_id: HubId,
        build: Build,
        hello_within: Duration,
        open: Open,
        published: Arc<PublishedWorkers>,
    ) -> Self {
        Self {
            name,
            hub_id,
            build,
            hello_within,
            open,
            capabilities: Mutex::new(Capabilities::default()),
            environment: Mutex::new(WorkerEnvironment::default()),
            connection: AsyncMutex::new(None),
            shut: watch::channel(false).0,
            published,
        }
    }

    /// Connects to the adapter, so a problem with it is found before anything needs it.
    pub(crate) async fn say_hello(&self) -> Result<(), ProviderError> {
        self.connection().await.map(drop)
    }

    /// Nothing starts it again.
    pub(crate) async fn shut_down(&self, grace: Duration) {
        self.shut.send_replace(true);
        let connection = self.connection.lock().await.take();
        if let Some(connection) = connection {
            connection.end(grace).await;
        }
    }

    pub(super) async fn connection(&self) -> Result<Arc<Connection>, ProviderError> {
        let mut current = self.connection.lock().await;
        if let Some(connection) = current.as_ref().filter(|c| c.calls.is_open()) {
            return Ok(connection.clone());
        }
        let mut shut = self.shut.subscribe();
        let shutting_down = || ProviderError::io(format!("starting provider {}'s adapter", self.name), shut_down());
        if *shut.borrow() {
            return Err(shutting_down());
        }
        let opened =
            (self.open)().map_err(|e| ProviderError::io(format!("starting provider {}'s adapter", self.name), e))?;
        let connection = Connection::start(opened);
        let hello = Hello {
            protocol_version: versions::PROVIDERS.newest,
            oldest_protocol_version: versions::PROVIDERS.oldest,
            hub_id: self.hub_id.clone(),
            build: self.build.version().to_string(),
        }
        .into_request();
        let failed = |e: io::Error| ProviderError::io(format!("saying hello to provider {}", self.name), e);
        let within = self.hello_within;
        let answer = tokio::select! {
            answer = tokio::time::timeout(within, connection.call(&hello)) => answer.map_err(|_| failed(timed_out()))?,
            _ = shut.wait_for(|shut| *shut) => return Err(shutting_down()),
        };
        let outcome = answer?.ok_or_else(|| failed(exited()))?;
        let HelloReply { protocol_version, provider: called, build, capabilities, environment } = match outcome {
            ProviderOutcome::Response(response) => HelloReply::read(response).map_err(|other| unexpected(&other))?,
            // Not with the adapter's own code, which would read as the answer to whatever needed the hello.
            ProviderOutcome::Error(e) => return Err(failed(io::Error::other(e.message))),
        };
        if !versions::PROVIDERS.speaks(protocol_version) {
            let speaks = versions::PROVIDERS;
            let chose = format!("the adapter chose protocol {protocol_version}, and this hub speaks {speaks}");
            return Err(failed(io::Error::other(chose)));
        }
        info!(name: "provider.said_hello", provider = self.name, called, build, "A provider's adapter said hello");
        *self.capabilities.lock() = capabilities;
        *self.environment.lock() = environment;
        *current = Some(connection.clone());
        Ok(connection)
    }

    /// Fails if the answer is of another kind than the request names.
    pub(super) async fn call<R: Request>(&self, request: R) -> Result<R::Reply, ProviderError> {
        let request = request.into_request();
        let failed = |e: io::Error| ProviderError::io(format!("asking provider {}", self.name), e);
        let mut asked_again = false;
        loop {
            let connection = self.connection().await?;
            let answer = tokio::time::timeout(ANSWERED_WITHIN, connection.call(&request))
                .await
                .map_err(|_| failed(timed_out()))?;
            match answer? {
                Some(ProviderOutcome::Response(response)) => {
                    return R::Reply::read(response).map_err(|other| unexpected(&other));
                }
                Some(ProviderOutcome::Error(e)) => return Err(ProviderError::Adapter(e)),
                None if !asked_again => {
                    warn!(
                        name: "provider.exited_unanswered",
                        provider = self.name,
                        "A provider's adapter exited before answering, so asking a new one"
                    );
                    asked_again = true;
                }
                None => return Err(failed(exited())),
            }
        }
    }
}

fn exited() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "its adapter exited")
}

fn shut_down() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "the hub is shutting down")
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "its adapter didn't answer")
}

fn unexpected(response: &ProviderResponse) -> ProviderError {
    ProviderError::io("a provider's adapter", io::Error::other(format!("unexpected answer {response:?}")))
}

/// What it writes to stderr goes to the hub's stderr.
pub(crate) fn process(command: AdapterCommand, machine: MachineEnvironment) -> Open {
    Box::new(move || {
        let Spawned { process, reader, writer } =
            child_process::spawn(&command.program, &command.args, &[], &machine, Stderr::Hubs)?;
        Ok(Opened { reader, writer, process: Some(process) })
    })
}

pub(super) struct Connection {
    pub(super) calls: Calls<ProviderOutcome>,
    /// Taken once it's being ended.
    pub(super) process: Mutex<Option<ChildProcess>>,
}

impl Connection {
    pub(super) fn start(opened: Opened) -> Arc<Self> {
        let exited = opened.process.as_ref().map(ChildProcess::exited);
        let connection = Arc::new(Self { calls: Calls::new(opened.writer), process: Mutex::new(opened.process) });
        tokio::spawn(read_frames(Arc::downgrade(&connection), opened.reader));
        // Its stdout can outlive it, held by something it started, so its exit ends the connection too.
        if let Some(exited) = exited {
            let connection = Arc::downgrade(&connection);
            tokio::spawn(async move {
                exited.await;
                if let Some(connection) = connection.upgrade().filter(|c| c.calls.is_open()) {
                    warn!(name: "provider.exited", "A provider's adapter exited");
                    connection.calls.end();
                }
            });
        }
        connection
    }

    /// `None` if the adapter has gone without answering.
    pub(super) async fn call(&self, request: &ProviderRequest) -> Result<Option<ProviderOutcome>, ProviderError> {
        let replied = match self.calls.send(|id| ProviderCall { id, request: request.clone() }).await {
            Ok(replied) => replied,
            Err(NotSent::Closed) => return Ok(None),
            Err(e @ NotSent::Encoding(_)) => return Err(ProviderError::io("asking an adapter", io::Error::other(e))),
        };
        Ok(replied.await.ok())
    }

    pub(super) async fn end(&self, grace: Duration) {
        self.calls.end();
        let process = self.process.lock().take();
        if let Some(process) = process {
            process.end(grace).await;
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let Some(process) = self.process.get_mut().take() else { return };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn(async move { process.end(ADAPTER_GRACE).await })),
            Err(_) => process.kill(),
        }
    }
}

async fn read_frames(connection: Weak<Connection>, reader: Box<dyn AsyncRead + Send + Unpin>) {
    let mut incoming = FrameReader::new(reader);
    loop {
        let read = incoming.next().await;
        let Some(connection) = connection.upgrade() else { return };
        let line = match read {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                warn!(name: "provider.unread", error = error_chain(&e), "Couldn't read from a provider's adapter");
                break;
            }
        };
        match frame::decode::<ProviderFrame>(line) {
            Ok(ProviderFrame::Reply { id, outcome }) => connection.calls.reply(id, outcome),
            Ok(ProviderFrame::Event { event }) => heard(&event),
            // A reply from a newer adapter ends its call rather than leaving it to wait until the connection closes.
            Err(e) => {
                if let Some(id) = frame::reply_id(line) {
                    let message = format!("a reply from the provider's adapter this hub can't read: {e}");
                    connection.calls.reply(id, ProviderOutcome::Error(ApiError::new(ErrorCode::Worker, message)));
                } else {
                    warn!(
                        name: "provider.frame_unread",
                        kind = ?e.classify(),
                        column = e.column(),
                        "Ignoring a frame from a provider's adapter that didn't parse"
                    );
                }
            }
        }
    }
    if let Some(connection) = connection.upgrade() {
        connection.calls.end();
    }
}

/// *Not built:* acting on these, such as by telling the workspace's sessions their instance is going.
fn heard(event: &ProviderEvent) {
    match event {
        ProviderEvent::InstanceEnding { instance_id, reason, .. } => {
            info!(name: "instance.ending", %instance_id, reason, "An instance is ending");
        }
        ProviderEvent::InstanceLost { instance_id, reason } => {
            warn!(name: "instance.lost", %instance_id, reason, "An instance was lost");
        }
        ProviderEvent::Unknown => {}
    }
}

#[async_trait]
impl Provider for AdapterProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities.lock().clone()
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        self.say_hello().await?;
        Ok(*self.environment.lock())
    }

    fn starts_or_stops_within(&self) -> Duration {
        // Each request to the adapter has as long, which is meant for a cloud's VM starting, since an adapter doesn't
        // say how long it takes. A start, up to its worker running, is two of them, a start and a connect.
        ANSWERED_WITHIN.saturating_mul(2)
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError> {
        self.call(Create { instance_id: instance_id.clone(), from: from.cloned(), size }).await
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        // The hub gives every adapter's start a ticket, and only the local provider's goes without.
        let ticket = ticket.cloned().ok_or(ProviderError::Unsupported("start a worker without a ticket"))?;
        // Its targets come with its hello, which a start can be the first to need.
        self.say_hello().await?;
        let targets = self.capabilities.lock().targets.clone();
        let published = self.published.for_targets(&targets, &workers.files).await.map_err(|e| {
            ProviderError::io(format!("finding the worker for provider {}'s machines", self.name), io::Error::other(e))
        })?;
        let workers = WorkerBuilds { files: workers.files.clone(), published };
        self.call(Start { instance_id: instance_id.clone(), workers, ticket }).await
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(EndWorker { instance_id: instance_id.clone() }).await
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(KillWorker { instance_id: instance_id.clone() }).await
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(Destroy { instance_id: instance_id.clone() }).await
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        Ok(self.call(List).await?.instances)
    }

    async fn open_preflight(
        &self,
        launch: &providers::OpenPreflight,
    ) -> Result<protocol::provider::Command, ProviderError> {
        self.call(launch.clone()).await
    }

    async fn worker_state(&self, instance_id: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        Ok(self.call(WorkerState { instance_id: instance_id.clone() }).await?.state)
    }

    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(MakeBaseImage { instance_id: instance_id.clone() }).await
    }
}
