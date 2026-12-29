use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::client::hub::HubStatus;
use protocol::client::v7::{ClientToHub, HubToClient};
use protocol::model::ClientDevice;
use rrpc::{Link, Request};
use rrpc_runtime::{Channel, Limits, Pipe, Server, Transport};
use tokio::io::{duplex, split};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

/// What an in-memory Client 7 test link does with a call or subscription.
pub enum SevenAction {
    Forward,
    /// Runs the real call, then returns `Disconnected` in place of its reply. The link stays up.
    RunThenDisconnect,
    Unsupported,
    HoldForever,
    Reply(Vec<u8>),
    /// Does the boxed action once the wait ends, without holding up whoever sent the call.
    After(Wait, Box<Self>),
}

type Wait = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;

/// Optional async gate called before replying in tests so the real rRPC command ticket stays open.
pub type SevenPause = Arc<dyn Fn(&str) -> Option<Wait> + Send + Sync>;

#[derive(Clone)]
pub struct SevenCloser(watch::Sender<bool>);

impl SevenCloser {
    pub fn is_closed(&self) -> bool {
        *self.0.borrow()
    }

    pub fn close(&self) {
        self.0.send_replace(true);
    }
}

pub struct SevenSession {
    pub client: rrpc::Client,
    pub session: Channel,
    /// What a client dialing over the network reads before it uses the connection.
    pub status: HubStatus,
    closer: SevenCloser,
}

impl SevenSession {
    pub fn closer(&self) -> SevenCloser {
        self.closer.clone()
    }
}

struct InMemory {
    server: Server,
    closed: watch::Receiver<bool>,
    /// Held until the connection closes, by the side the client calls.
    _registered: Option<Registered>,
}

/// Keeps this connection registered so `Connection.set_activity` applies until it closes.
struct Registered {
    _revoke: watch::Sender<bool>,
    _in_use: crate::hub::InUse,
}

impl Transport for InMemory {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        let mut closed = self.closed.clone();
        Box::pin(async move {
            if *closed.borrow() {
                return Err(rrpc::Error::Disconnected);
            }
            let (client, hub) = duplex(4096);
            let (read, write) = split(hub);
            let server = self.server.clone();
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    Ok(_) = closed.wait_for(|value| *value) => {}
                    _ = server.serve(Pipe::new(write, read)) => {}
                }
            });
            let (read, write) = split(client);
            Ok(Pipe::new(write, read))
        })
    }
}

impl Hub {
    pub fn seven_for_test(self: &Arc<Self>, key: &str, executor: Handle) -> rrpc::Client {
        self.seven_allowing(key, executor, |_| std::future::ready(true))
    }

    /// Refuse individual snapshots or subscriptions at the in-memory link. Other calls run on the real server.
    pub fn seven_allowing<F: Future<Output = bool> + Send + 'static>(
        self: &Arc<Self>,
        key: &str,
        executor: Handle,
        allow: impl Fn(&Request) -> F + Send + Sync + 'static,
    ) -> rrpc::Client {
        self.seven_with(key, executor, allow, |_| SevenAction::Forward)
    }

    /// Like [`Self::seven_allowing`], also intercepting unary calls and snapshots before they reach the server, and
    /// what a subscription opens with.
    pub fn seven_with<F: Future<Output = bool> + Send + 'static>(
        self: &Arc<Self>,
        key: &str,
        executor: Handle,
        allow: impl Fn(&Request) -> F + Send + Sync + 'static,
        intercept: impl Fn(&Request) -> SevenAction + Send + Sync + 'static,
    ) -> rrpc::Client {
        self.seven_session_with(key, executor, allow, intercept, None, None).client
    }

    /// A client whose computer the hub can use, called `name`, which answers the hub's calls with `serves`.
    pub fn seven_serving(
        self: &Arc<Self>,
        key: &str,
        name: &str,
        executor: Handle,
        serves: rrpc::Router,
    ) -> SevenSession {
        let forward = |_: &Request| SevenAction::Forward;
        self.seven_session_with(key, executor, |_| std::future::ready(true), forward, None, Some((name, serves)))
    }

    /// Like [`Self::seven_with`], returning the underlying runtime session and closer so tests can
    /// drain admitted commands, disconnect the in-memory link, and pause server replies. A client that `serves` is
    /// called by its name.
    pub fn seven_session_with<F: Future<Output = bool> + Send + 'static>(
        self: &Arc<Self>,
        key: &str,
        executor: Handle,
        allow: impl Fn(&Request) -> F + Send + Sync + 'static,
        intercept: impl Fn(&Request) -> SevenAction + Send + Sync + 'static,
        pause: Option<SevenPause>,
        serves: Option<(&str, rrpc::Router)>,
    ) -> SevenSession {
        let limits = Limits::default();
        let (access, revoke) = ClientAccess::for_test(key);
        let in_use = self.updates.clients.connection();
        let activity = in_use.reports.clone();
        let (close, closed) = watch::channel(false);
        let link = serves.map(|(name, serves)| {
            let streams = InMemory { server: Server::new(serves, limits), closed: closed.clone(), _registered: None };
            let mut back = rrpc_runtime::Session::new(HubToClient::spec());
            let channel = Channel::with_executor(streams, limits, executor.clone());
            assert!(back.authenticated(&channel).is_ok(), "new in-memory channel");
            let device = ClientDevice { id: key.into(), name: name.to_owned() };
            let joined = self.client_joined(device, access.clone(), back.client());
            let (link, mut closed) = (joined.0.clone(), closed.clone());
            // Until the session is closed or dropped.
            executor.spawn(async move {
                let _ = closed.wait_for(|value| *value).await;
                drop((joined, back));
            });
            link
        });
        let hub = self.clone();
        let service = Service { readers: Arc::default(), hub, access, limits, paired: None, activity, link, pause };
        let streams = InMemory {
            server: Server::new(ClientToHub::server(service), limits).with_server_drain(self.client_commands.clone()),
            closed,
            _registered: Some(Registered { _revoke: revoke, _in_use: in_use }),
        };
        let channel = Channel::with_executor(streams, limits, executor.clone());
        let mut session = rrpc_runtime::Session::new(ClientToHub::spec());
        assert!(session.authenticated(&channel).is_ok(), "new in-memory channel");
        let client = ClientToHub::client(Filtered { session, executor, allow, intercept });
        SevenSession { client, session: channel, status: self.activity(), closer: SevenCloser(close) }
    }
}

struct Filtered<F, I> {
    session: rrpc_runtime::Session,
    executor: Handle,
    allow: F,
    intercept: I,
}

fn act(
    session: &rrpc::Client,
    executor: &Handle,
    request: Request,
    action: SevenAction,
    deadline: Instant,
) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
    match action {
        SevenAction::Unsupported => Err(rrpc::Error::Unsupported),
        SevenAction::Forward => session.enqueue(request),
        SevenAction::RunThenDisconnect => {
            let sent = session.enqueue(request)?;
            Ok(rrpc::Pending::new(
                deadline,
                Box::pin(async move {
                    sent.await?;
                    Err(rrpc::Error::Disconnected)
                }),
            ))
        }
        SevenAction::HoldForever => Ok(rrpc::Pending::new(deadline, Box::pin(std::future::pending()))),
        SevenAction::Reply(bytes) => Ok(rrpc::Pending::new(deadline, Box::pin(std::future::ready(Ok(bytes))))),
        SevenAction::After(wait, then) => {
            // Spawned, so a held command still goes once it's let go of, even if nobody waits for its answer.
            let (session, handle) = (session.clone(), executor.clone());
            let answer = executor.spawn(async move {
                wait.await;
                act(&session, &handle, request, *then, deadline)?.await
            });
            Ok(rrpc::Pending::new(deadline, Box::pin(async move { answer.await.map_err(|_| rrpc::Error::Internal)? })))
        }
    }
}

impl<F, A, I> Link for Filtered<F, I>
where
    F: Fn(&Request) -> A + Send + Sync + 'static,
    A: Future<Output = bool> + Send + 'static,
    I: Fn(&Request) -> SevenAction + Send + Sync + 'static,
{
    fn enqueue(&self, request: Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        let deadline = request.deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(60));
        let action = (self.intercept)(&request);
        act(&self.session.client(), &self.executor, request, action, deadline)
    }

    fn exchange(&self, request: Request) -> rrpc::Task<'_, rrpc::Opening> {
        Box::pin(async move {
            if !(self.allow)(&request).await {
                return Err(rrpc::Error::Unauthorized);
            }
            if request.method.kind != rrpc::Kind::Snapshot {
                let action = (self.intercept)(&request);
                let mut opening = self.session.client().exchange(request).await?;
                if matches!(action, SevenAction::RunThenDisconnect) {
                    return Err(rrpc::Error::Disconnected);
                }
                if let (SevenAction::Reply(given), rrpc::Opening::Accepted { initial, through, .. }) =
                    (action, &mut opening)
                {
                    (*initial, *through) = (given, 0);
                }
                return Ok(opening);
            }
            let mut action = (self.intercept)(&request);
            if let SevenAction::After(wait, then) = action {
                // Spawned, so a test sees a held call even once nothing waits for it.
                self.executor.spawn(wait).await.map_err(|_| rrpc::Error::Internal)?;
                action = *then;
            }
            match action {
                SevenAction::Forward => self.session.client().exchange(request).await,
                SevenAction::Unsupported => Err(rrpc::Error::Unsupported),
                SevenAction::HoldForever => std::future::pending().await,
                SevenAction::RunThenDisconnect => {
                    self.session.client().exchange(request).await?;
                    Err(rrpc::Error::Disconnected)
                }
                SevenAction::Reply(initial) => Ok(rrpc::Opening::Accepted { initial, through: 0, next: None }),
                SevenAction::After(..) => Err(rrpc::Error::Internal),
            }
        })
    }
}
