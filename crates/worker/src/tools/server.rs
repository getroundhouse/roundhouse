use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agents::HubToolServer;
use parking_lot::Mutex;
use protocol::Build;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChatId, RunId};
use protocol::worker::ToolsToken;
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tracing::{info, warn};

use super::proxy::Proxy;
use super::{Computers, HubCalls, http};

pub(super) const PATH: &str = "/mcp";

pub(super) const BROWSER_PATH: &str = "/browser";

pub(super) const COMPUTER_PATH: &str = "/computer";

/// Something listening on 127.0.0.1 answers at once, and nothing listening refuses at once, so this is only reached
/// by something stuck, which isn't worth taking the port over.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Long enough for a connection that failed to be taken, such as for want of file descriptors, to free what it needs.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// As many as four agents keep open: each up to two to each of the worker's three servers, and to each of ten of the
/// hub's one for a call under way and one for its stream of events. A connection to a hub's server takes a second
/// descriptor, for the worker's connection to it, so this many take 184 of the 256 a Mac gives a process when 24 are to
/// the worker's servers, as four agents' are, and 208 at most. Four chats' helpers take two more each, for their input
/// and output, leaving 40 to agents, git and scripts. *Unconfirmed:* that 40 is enough.
pub(super) const MAX_CONNECTIONS: usize = 104;

/// The servers an agent has, which are `None` until its launch has found them.
pub(crate) type Given = Arc<Mutex<Option<agents::ToolServers>>>;

#[derive(Debug)]
pub(crate) struct Caller {
    pub(crate) turn: tokio::sync::watch::Receiver<Option<u64>>,
    pub(crate) last_list: tokio::sync::watch::Sender<Option<super::changes::Seen>>,
    pub(crate) questions: agents::ChatQuestions,
    pub(crate) chat_id: ChatId,
    pub(crate) run: RunId,
    pub(crate) worktree: PathBuf,
    pub(crate) listings: tokio::sync::mpsc::Sender<super::Listing>,
    pub(crate) given: Given,
}

#[cfg(test)]
impl Caller {
    pub(super) fn for_a_test(session: &str) -> Self {
        Self {
            turn: tokio::sync::watch::channel(None).1,
            last_list: tokio::sync::watch::Sender::new(None),
            questions: agents::ChatQuestions::default(),
            listings: tokio::sync::mpsc::channel(1).0,
            chat_id: session.into(),
            run: RunId::new(1),
            worktree: "/no/worktree".into(),
            given: Given::default(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Addresses {
    pub(crate) tools: String,
    pub(crate) browser: String,
    pub(crate) computer: String,
    pub(crate) servers: Vec<HubToolServer>,
}

pub(crate) struct Tools {
    pub(crate) catalog: tokio::sync::watch::Sender<Option<protocol::worker::catalog::ToolCatalog>>,
    pub(crate) hub: Arc<HubCalls>,
    pub(crate) build: Build,
    /// Kept while the worker runs, since a session's token doesn't change.
    pub(super) tokens: Mutex<HashMap<ToolsToken, Arc<Caller>>>,
    pub(crate) proxy: Proxy,
    /// Each chat's helper for using apps, which the `computer` server's tools act through.
    pub(crate) computers: Arc<Computers>,
    // Starts and address lookups wait for the port probe. Shutdown must work even from Drop.
    starting: tokio::sync::Mutex<()>,
    pub(super) serving: Mutex<Serving>,
}

pub(super) enum Serving {
    NotYet,
    On {
        port: u16,
        accepting: JoinHandle<()>,
    },
    /// The worker is stopping, so nothing may serve again, or it would keep the worker running.
    Stopped,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ServeError {
    #[error("the worker is stopping")]
    Stopping,
    #[error("couldn't serve the worker's tools: {0}")]
    Bind(#[from] io::Error),
}

impl From<ServeError> for ApiError {
    fn from(error: ServeError) -> Self {
        Self::new(ErrorCode::Worker, error.to_string())
    }
}

impl Tools {
    pub(crate) fn new(hub: Arc<HubCalls>, build: Build, computers: Computers) -> Self {
        let (tokens, serving) = (Mutex::new(HashMap::new()), Mutex::new(Serving::NotYet));
        let computers = Arc::new(computers);
        Self {
            hub,
            build,
            tokens,
            catalog: tokio::sync::watch::Sender::new(None),
            proxy: Proxy::default(),
            computers,
            serving,
            starting: tokio::sync::Mutex::new(()),
        }
    }

    pub(crate) fn admit(&self, token: ToolsToken, caller: Caller) -> Arc<Caller> {
        let caller = Arc::new(caller);
        self.tokens.lock().insert(token, caller.clone());
        caller
    }

    pub(crate) fn caller_for(&self, token: &ToolsToken) -> Option<Arc<Caller>> {
        self.tokens.lock().get(token).cloned()
    }
}

#[cfg(test)]
impl Tools {
    /// Its chats' helpers are stand-ins, which record their PIDs nowhere a test reads.
    pub(crate) fn for_a_test(hub: HubCalls) -> Self {
        let computers = Computers::stand_in(PathBuf::from("/no/records"));
        Self::new(Arc::new(hub), Build::UNSTAMPED, computers)
    }
}

impl Tools {
    /// `None` unless serving. Waits for a start that's under way.
    pub(crate) async fn addresses(&self) -> Option<Addresses> {
        let _started = self.starting.lock().await;
        self.addresses_now()
    }

    pub(crate) fn addresses_now(&self) -> Option<Addresses> {
        let port = match *self.serving.lock() {
            Serving::On { port, .. } => port,
            Serving::NotYet | Serving::Stopped => return None,
        };
        let at = |path: &str| format!("http://{}:{port}{path}", Ipv4Addr::LOCALHOST);
        let servers = self.proxy.paths().into_iter();
        let servers = servers.map(|(id, name, path)| HubToolServer { id, name, url: at(&path) }).collect();
        Some(Addresses { tools: at(PATH), browser: at(BROWSER_PATH), computer: at(COMPUTER_PATH), servers })
    }

    /// Prefer the last port on first bind. Once serving, every caller gets the same port.
    pub(crate) async fn serve(self: &Arc<Self>, port: Option<u16>) -> Result<u16, ServeError> {
        self.start(bind(port)).await
    }

    pub(super) async fn start(
        self: &Arc<Self>,
        bind: impl Future<Output = io::Result<TcpListener>>,
    ) -> Result<u16, ServeError> {
        let _starting = self.starting.lock().await;
        match *self.serving.lock() {
            Serving::On { port, .. } => return Ok(port),
            Serving::Stopped => return Err(ServeError::Stopping),
            Serving::NotYet => {}
        }
        let listener = bind.await?;
        let port = listener.local_addr()?.port();
        let mut serving = self.serving.lock();
        if matches!(*serving, Serving::Stopped) {
            return Err(ServeError::Stopping);
        }
        let accepting = tokio::spawn(accept(listener, self.clone(), port));
        *serving = Serving::On { port, accepting };
        Ok(port)
    }

    pub(crate) fn stop_accepting(&self) -> Option<JoinHandle<()>> {
        let Serving::On { accepting, .. } = std::mem::replace(&mut *self.serving.lock(), Serving::Stopped) else {
            return None;
        };
        accepting.abort();
        Some(accepting)
    }

    pub(crate) async fn stop(&self) {
        if let Some(accepting) = self.stop_accepting() {
            let _cancelled = accepting.await;
        }
    }
}

async fn bind(port: Option<u16>) -> io::Result<TcpListener> {
    match port {
        Some(port) => match listen_again(port).await {
            Ok(listener) => Ok(listener),
            Err(e) => {
                info!(
                    name: "tools.port_moved",
                    port,
                    error = %e,
                    "The worker's tools go on another port, since they can't have theirs again"
                );
                listen(0, false)
            }
        },
        None => listen(0, false),
    }
}

/// Connections still closing refuse the port to a listener that doesn't ask to reuse it, but on a Mac one that asks can
/// also take what's sent to 127.0.0.1 from another program on every address, so it asks only when nothing answers.
async fn listen_again(port: u16) -> io::Result<TcpListener> {
    match listen(port, false) {
        Err(e) if e.kind() == io::ErrorKind::AddrInUse && cfg!(unix) && !answered(port).await => listen(port, true),
        listened => listened,
    }
}

/// A listener on 127.0.0.1, which may reuse its port if `reuse` says, and always on Linux, where reuse never lets it
/// listen over another. On Windows reuse would take the port from whoever has it, so `reuse` is only for Unix.
pub(super) fn listen(port: u16, reuse: bool) -> io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    if cfg!(target_os = "linux") || reuse {
        socket.set_reuseaddr(true)?;
    }
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    socket.listen(128)
}

pub(super) async fn answered(port: u16) -> bool {
    let connecting = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    !matches!(tokio::time::timeout(PROBE_TIMEOUT, connecting).await, Ok(Err(_)))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pause after a connection that couldn't be taken, for what it needed to come free"
)]
async fn accept(listener: TcpListener, tools: Arc<Tools>, port: u16) {
    // Dropped when serving stops, which ends every connection with it.
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) if connections.len() >= MAX_CONNECTIONS => {
                    warn!(
                        name: "tools.connection_refused",
                        open = MAX_CONNECTIONS,
                        "The worker's tools turned a connection away, with as many open as they take"
                    );
                    drop(stream);
                }
                Ok((stream, _)) => {
                    connections.spawn(http::serve_connection(stream, tools.clone(), port));
                }
                Err(e) => {
                    warn!(name: "tools.connection_failed", error = %e, "The worker's tools couldn't take a connection");
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}
