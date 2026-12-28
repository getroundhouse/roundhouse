#![cfg(test)]
//! A worker over a real connection, with the test as its hub.

use std::future::pending;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use connection_iroh::{
    BindEndpoint, BindSockets, DialOptions, Dialer, Endpoint, EndpointAddr, EndpointBinder, EndpointSpec,
    OnListenerRebound, RecoveringListener, RelayMode, SecretKey, TransportError,
};
use protocol::worker::connection::{StopOutcome, WorkerClient};
use protocol::worker::sessions::SessionsClient;
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxyClient};
use protocol::worker::v7::{HubToWorker, WorkerV7};
use rrpc_iroh::Iroh;
use rrpc_runtime::Connection;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use waiting::task::for_signal;

use super::worker_ending::{Agent, delivery, is_pending};
use crate::session::OpenSessions;
use crate::tools::stand_in_hub::{self, Call};
use crate::{ComputerHelper, Config, DialFailed, TestToolsV7, WorkerToolsV7, claim_instance, serve_dialing_v7};

struct Listening;

fn spec(alpns: Vec<Vec<u8>>) -> EndpointSpec {
    let (key, sockets) = (SecretKey::generate(), BindSockets::Loopback(0));
    EndpointSpec { key, sockets, relay: RelayMode::Disabled, alpns, transport: None, portmapper: false }
}

impl BindEndpoint for Listening {
    type Error = TransportError;

    async fn bind(&self, binder: &EndpointBinder) -> Result<Endpoint, TransportError> {
        binder.bind(spec(vec![WorkerV7::ALPN.to_vec()])).await
    }
}

impl OnListenerRebound for Listening {
    async fn on_rebound(&self, _: &Endpoint) {}
}

/// With `room`'s `bin` first on its `PATH`.
pub(super) fn config(room: &Path) -> Config {
    let mut machine = process::testing::WholeEnvironment::for_a_test(&room.join("home"));
    machine.put_first_on_path(&room.join("bin"));
    let helper = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
    let computer_helper = ComputerHelper(process::Program::new(helper, ["ready"]));
    Config { computer_helper, ..Config::for_test(room, machine.given()) }
}

/// What a test changes before the worker starts.
pub(super) struct Starting {
    pub(super) room: tempfile::TempDir,
    pub(super) config: Config,
    /// Prepared with these agents.
    pub(super) chats: Vec<(&'static str, Agent)>,
    pub(super) hold_reply: Option<Arc<Notify>>,
    pub(super) stops_with: Pin<Box<dyn Future<Output = ()> + Send>>,
}

/// A worker that dials a hub on this machine, and its room there.
pub(super) struct Running {
    hub: RecoveringListener<Listening, Listening>,
    pub(super) dials: Arc<AtomicUsize>,
    pub(super) sessions: Arc<OpenSessions>,
    pub(super) tools: TestToolsV7,
    pub(super) task: JoinHandle<io::Result<()>>,
    pub(super) room: tempfile::TempDir,
}

/// The hub's end of one of its connections.
pub(super) struct Hub {
    pub(super) rpc: Connection<WorkerV7>,
    pub(super) link: SessionsClient,
    /// What the worker's agents ask of it.
    pub(super) asked: mpsc::UnboundedReceiver<Call>,
    calls: rrpc_runtime::Session,
}

impl Starting {
    pub(super) fn new() -> Self {
        let room = tempfile::tempdir().unwrap();
        let config = config(room.path());
        Self { room, config, chats: Vec::new(), hold_reply: None, stops_with: Box::pin(pending()) }
    }

    pub(super) async fn run(self) -> Running {
        let Self { room, config, chats, hold_reply, stops_with } = self;
        let hub = RecoveringListener::bind(Listening, Listening).await.unwrap();
        let at = hub.current_endpoint().unwrap();
        let address = at.bound_sockets().into_iter().fold(EndpointAddr::new(at.id()), EndpointAddr::with_ip_addr);
        let dials = Arc::new(AtomicUsize::new(0));
        let claim = claim_instance(&config.state_dir).unwrap();
        let mut owner = WorkerToolsV7::new(config);
        let (sessions, tools) = (owner.sessions(), owner.tools_for_test());
        owner.hold_reply = hold_reply;
        for (id, agent) in chats {
            sessions.prepare(id.into(), agent.prepared()).unwrap();
        }
        let (dialer, counted) = (Dialer::bind(spec(Vec::new())).await.unwrap(), dials.clone());
        let task = tokio::spawn(async move {
            let dial = || async {
                counted.fetch_add(1, Ordering::SeqCst);
                let answer = dialer.dial(address.clone(), &[WorkerV7::ALPN], DialOptions::default()).await;
                let hub = answer.map_err(|error| DialFailed::Unreachable(error.to_string()))?;
                Ok(("w".into(), hub.connection))
            };
            let served = serve_dialing_v7(dial, &claim, owner, waiting::LIMIT, stops_with).await;
            // As the worker's program does. Otherwise the hub may never hear that the connection closed.
            dialer.close().await;
            served
        });
        Running { hub, dials, sessions, tools, task, room }
    }
}

impl Running {
    /// With a session for each of `chats`.
    pub(super) async fn with(chats: Vec<(&'static str, Agent)>) -> Self {
        Starting { chats, ..Starting::new() }.run().await
    }

    pub(super) async fn dialed(&self) -> Hub {
        let wire = for_signal("the worker to dial", self.hub.accept()).await.unwrap().await.unwrap();
        let (router, asked) = stand_in_hub::served();
        let rpc = Connection::<WorkerV7>::builder(Iroh::new(wire)).serve(router).start().unwrap();
        let mut calls = rrpc_runtime::Session::new(HubToWorker::spec());
        calls.authenticated(rpc.channel()).unwrap();
        Hub { link: SessionsClient::new(calls.client()), rpc, asked, calls }
    }

    /// A folder for a chat to work in.
    pub(super) fn worktree(&self) -> PathBuf {
        let worktree = self.room.path().join("worktree");
        std::fs::create_dir_all(&worktree).unwrap();
        worktree
    }

    pub(super) async fn ended(self) -> tempfile::TempDir {
        for_signal("the worker to finish", self.task).await.unwrap().unwrap();
        self.room
    }

    pub(super) async fn finished(self) {
        let dials = self.dials.clone();
        self.ended().await;
        assert_eq!(dials.load(Ordering::SeqCst), 1, "it dialed again");
    }
}

impl Hub {
    pub(super) fn client(&self) -> rrpc::Client {
        self.calls.client()
    }

    pub(super) async fn stops_the_worker(&self) {
        let answer = WorkerClient::new(self.client()).shutdown().into_future();
        assert_eq!(for_signal("the worker to answer", answer).await, Ok(StopOutcome::Stopping));
    }

    pub(super) async fn deliver(&self, chat: &str, id: &str) -> rrpc::Result<()> {
        self.link.deliver(chat.into(), delivery(id)).await
    }

    /// Where an agent finds its tools.
    pub(super) async fn tools(&self) -> u16 {
        let listening = ToolProxyClient::new(self.client()).listen(None).await.unwrap();
        let ListenOutcome::Listening(port) = listening else { panic!("not listening: {listening:?}") };
        port.get()
    }

    pub(super) async fn call(&mut self) -> Call {
        for_signal("a call to the hub", self.asked.recv()).await.unwrap()
    }

    pub(super) async fn is_open(&self) -> bool {
        is_pending(pin!(self.rpc.closed())).await
    }

    pub(super) async fn closed(&self) {
        for_signal("the worker to close the connection", self.rpc.closed()).await;
    }
}
