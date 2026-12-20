use std::io;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{HubId, ProviderDeclaration};
use protocol::provider::machines::GithubCredentials;
use protocol::provider::{
    ANSWERED_WITHIN, Hello, HelloReply, ProviderCall, ProviderEvent, ProviderFrame, ProviderOutcome, ProviderRequest,
    ProviderResponse, Reply, Request,
};
use protocol::{Build, frame};
use providers::ProviderError;
use tokio::io::AsyncRead;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tracing::{info, warn};

use super::opening::{Open, Opened, Protocol};
use super::state::{ProgramState, Reporting};
use super::v2;
use crate::calls::{Calls, NotSent};
use crate::child_process::ChildProcess;
use crate::frames::FrameReader;
use crate::published_workers::PublishedWorkers;
use crate::versions;

/// How long a provider's program gets to exit once its stdin closes.
pub(crate) const PROGRAM_GRACE: Duration = Duration::from_secs(5);

pub(crate) struct ProgramProvider {
    pub(super) name: String,
    pub(super) hub_id: HubId,
    pub(super) build: Build,
    pub(super) hello_within: Duration,
    pub(super) open: Open,
    pub(super) state: watch::Sender<ProgramState>,
    pub(super) connection: AsyncMutex<Option<Arc<Connection>>>,
    /// Set once the hub is shutting down, which gives up on a hello in flight and starts no more programs.
    pub(super) shut: watch::Sender<bool>,
    /// Shared by every provider, so a record is read once for the hub.
    pub(super) published: Arc<PublishedWorkers>,
}

impl ProgramProvider {
    /// Its program starts when it's first asked something, or told to say hello.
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
            state: watch::channel(ProgramState::starting()).0,
            connection: AsyncMutex::new(None),
            shut: watch::channel(false).0,
            published,
        }
    }

    /// Connects to the provider, so a problem with it is found before anything needs it.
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
        self.connection_by(None).await
    }

    pub(super) async fn connection_by(&self, deadline: Option<Instant>) -> Result<Arc<Connection>, ProviderError> {
        let mut current = self.connection.lock().await;
        if let Some(connection) = current.as_ref().filter(|c| c.is_open()) {
            return Ok(connection.clone());
        }
        let mut shut = self.shut.subscribe();
        let shutting_down = || ProviderError::io(format!("starting provider {}'s program", self.name), shut_down());
        if *shut.borrow() {
            return Err(shutting_down());
        }
        let reporting = Reporting::connecting(&self.state, self.open.protocol);
        let opened = tokio::select! {
            opened = self.open.start(deadline) => opened,
            _ = shut.wait_for(|shut| *shut) => return Err(shutting_down()),
        };
        let opened = opened.map_err(|e| ProviderError::io(format!("starting provider {}'s program", self.name), e))?;
        let connection = tokio::select! {
            biased;
            connected = self.connect(opened, reporting, deadline) => connected?,
            _ = shut.wait_for(|shut| *shut) => return Err(shutting_down()),
        };
        *current = Some(connection.clone());
        Ok(connection)
    }

    async fn connect(
        &self,
        opened: Opened,
        reporting: Reporting,
        deadline: Option<Instant>,
    ) -> Result<Arc<Connection>, ProviderError> {
        let child = Child(AsyncMutex::new(opened.process));
        match self.open.protocol {
            Protocol::One => {
                let connection = Connection::new(Channel::Json(Calls::new(opened.writer)), child);
                tokio::spawn(read_frames(Arc::downgrade(&connection), opened.reader));
                connection.watch_exit().await;
                let declaration = self.hello(&connection).await?;
                connection.connected(reporting, declaration);
                Ok(connection)
            }
            Protocol::Two => {
                let (rpc, declaration) = tokio::select! {
                    biased;
                    () = child.exited() => return Err(ProviderError::io("opening machines", exited())),
                    result = self.open_machines(opened.reader, opened.writer, deadline) => result?,
                };
                let connection = Connection::new(Channel::Typed(Arc::new(rpc)), child);
                connection.connected(reporting, declaration);
                connection.watch_exit().await;
                connection.watch_rpc();
                Ok(connection)
            }
        }
    }

    // Goes at provider protocol 3. Provider 1 binds the program and reads its declaration in JSON.
    async fn hello(&self, connection: &Connection) -> Result<ProviderDeclaration, ProviderError> {
        let hello = Hello {
            protocol_version: versions::PROVIDERS.newest,
            oldest_protocol_version: versions::PROVIDERS.oldest,
            hub_id: self.hub_id.clone(),
            build: self.build.version().to_string(),
        }
        .into_request();
        let failed = |e: io::Error| ProviderError::io(format!("saying hello to provider {}", self.name), e);
        let within = self.hello_within;
        let answer = tokio::time::timeout(within, connection.call(&hello)).await.map_err(|_| failed(timed_out()))?;
        let outcome = answer?.ok_or_else(|| failed(exited()))?;
        let HelloReply { info, protocol_version, provider: called, build, capabilities, environment } = match outcome {
            ProviderOutcome::Response(response) => HelloReply::read(response).map_err(|other| unexpected(&other))?,
            // Not with the provider's own code, which would read as the answer to whatever needed the hello.
            ProviderOutcome::Error(e) => return Err(failed(io::Error::other(e.message))),
        };
        if !versions::PROVIDERS.speaks(protocol_version) {
            let speaks = versions::PROVIDERS;
            let chose = format!("the provider chose protocol {protocol_version}, and this hub speaks {speaks}");
            return Err(failed(io::Error::other(chose)));
        }
        info!(name: "provider.said_hello", provider = self.name, called, build, "A provider's program said hello");
        Ok(ProviderDeclaration { info: info.map(|info| *info), capabilities, environment })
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
                Some(ProviderOutcome::Error(e)) => return Err(ProviderError::Answered(e)),
                None if !asked_again => {
                    warn!(
                        name: "provider.exited_unanswered",
                        provider = self.name,
                        "A provider's program exited before answering, so asking a new one"
                    );
                    asked_again = true;
                }
                None => return Err(failed(exited())),
            }
        }
    }
}

fn exited() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "its program exited")
}

fn shut_down() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "the hub is shutting down")
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "its program didn't answer")
}

fn unexpected(response: &ProviderResponse) -> ProviderError {
    ProviderError::io("a provider's program", io::Error::other(format!("unexpected answer {response:?}")))
}

enum Channel {
    Json(Calls<ProviderOutcome>),
    Typed(Arc<v2::Rpc>),
}

pub(super) struct Connection {
    channel: Channel,
    reporting: Mutex<Option<Reporting>>,
    child: Child,
}

/// Even an abandoned preface must release the child.
struct Child(AsyncMutex<Option<ChildProcess>>);

impl Child {
    async fn exited(&self) {
        let exited = self.0.lock().await.as_ref().map(ChildProcess::exited);
        if let Some(exited) = exited {
            exited.await;
        } else {
            std::future::pending::<()>().await;
        }
    }
}

impl Connection {
    fn new(channel: Channel, child: Child) -> Arc<Self> {
        Arc::new(Self { channel, reporting: Mutex::default(), child })
    }

    pub(super) fn rpc(&self) -> Option<&v2::Rpc> {
        match &self.channel {
            Channel::Json(_) => None,
            Channel::Typed(rpc) => Some(rpc),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        match &self.channel {
            Channel::Json(calls) => calls.is_open(),
            Channel::Typed(_) => self.reporting.lock().is_some(),
        }
    }

    pub(super) fn github_credentials(&self) -> Option<GithubCredentials> {
        match &self.channel {
            Channel::Json(calls) if calls.writer_closed() => None,
            Channel::Typed(rpc) if rpc.is_stopped() => None,
            Channel::Json(_) | Channel::Typed(_) => self.reporting.lock().as_ref()?.github_credentials(),
        }
    }

    // Its stdout can outlive it, held by something it started.
    async fn watch_exit(self: &Arc<Self>) {
        if let Some(exited) = self.child.0.lock().await.as_ref().map(ChildProcess::exited) {
            let connection = Arc::downgrade(self);
            tokio::spawn(async move {
                exited.await;
                if let Some(connection) = connection.upgrade().filter(|c| c.is_open()) {
                    warn!(name: "provider.exited", "A provider's program exited");
                    connection.disconnected();
                }
            });
        }
    }

    fn watch_rpc(self: &Arc<Self>) {
        let Channel::Typed(rpc) = &self.channel else { return };
        let (rpc, connection) = (rpc.clone(), Arc::downgrade(self));
        tokio::spawn(async move {
            rpc.closed().await;
            if let Some(connection) = connection.upgrade() {
                connection.end(PROGRAM_GRACE).await;
            }
        });
    }

    fn connected(&self, reporting: Reporting, declaration: ProviderDeclaration) {
        let mut held = self.reporting.lock();
        reporting.connected(declaration);
        if !matches!(&self.channel, Channel::Json(calls) if !calls.is_open()) {
            *held = Some(reporting);
        }
    }

    fn disconnected(&self) {
        // Give up the old connection's right to report before another program can start.
        let mut held = self.reporting.lock();
        held.take();
        match &self.channel {
            Channel::Json(calls) => calls.end(),
            Channel::Typed(rpc) => rpc.close(rrpc::Error::Disconnected),
        }
    }

    /// `None` if the provider has gone without answering.
    pub(super) async fn call(&self, request: &ProviderRequest) -> Result<Option<ProviderOutcome>, ProviderError> {
        let Channel::Json(calls) = &self.channel else {
            return Err(ProviderError::Unsupported("send a Provider 1 request over Provider 2"));
        };
        let replied = match calls.send(|id| ProviderCall { id, request: request.clone() }).await {
            Ok(replied) => replied,
            Err(NotSent::Closed) => return Ok(None),
            Err(e @ NotSent::Encoding(_)) => return Err(ProviderError::io("asking a provider", io::Error::other(e))),
        };
        Ok(replied.await.ok())
    }

    pub(super) async fn end(&self, grace: Duration) {
        self.disconnected();
        // Transport loss and shutdown share one wait. Cancellation leaves the child in its owner's hands.
        let mut child = self.child.0.lock().await;
        if let Some(process) = child.as_ref() {
            process.end(grace).await;
            *child = None;
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Channel::Typed(rpc) = &self.channel {
            rpc.close(rrpc::Error::Disconnected);
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let Some(process) = self.0.get_mut().take() else { return };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn(async move { process.end(PROGRAM_GRACE).await })),
            Err(_) => process.kill(),
        }
    }
}

async fn read_frames(connection: Weak<Connection>, reader: Box<dyn AsyncRead + Send + Unpin>) {
    let mut incoming = FrameReader::new(reader);
    loop {
        let read = incoming.next().await;
        let Some(connection) = connection.upgrade() else { return };
        let Channel::Json(calls) = &connection.channel else { return };
        let line = match read {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                warn!(name: "provider.unread", error = error_chain(&e), "Couldn't read from a provider's program");
                break;
            }
        };
        match frame::decode::<ProviderFrame>(line) {
            Ok(ProviderFrame::Reply { id, outcome }) => calls.reply(id, outcome),
            Ok(ProviderFrame::Event { event }) => heard(&event),
            // A reply from a newer provider ends its call rather than leaving it to wait until the connection closes.
            Err(e) => {
                if let Some(id) = frame::reply_id(line) {
                    let message = format!("a reply from the provider's program this hub can't read: {e}");
                    calls.reply(id, ProviderOutcome::Error(ApiError::new(ErrorCode::Worker, message)));
                } else {
                    warn!(
                        name: "provider.frame_unread",
                        kind = ?e.classify(),
                        column = e.column(),
                        "Ignoring a frame from a provider's program that didn't parse"
                    );
                }
            }
        }
    }
    if let Some(connection) = connection.upgrade() {
        connection.disconnected();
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
