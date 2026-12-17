//! A host authorizes one peer and chooses the incoming router before any exchange can run.

use std::marker::PhantomData;
use std::sync::Arc;

use rrpc_core::{Client, Direction, Error, Profile, Result, Router, Side, Task};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::{Compression, Limits, Pipe, Server, Session, Transport};

/// Complete any per-stream setup, such as checking an Iroh prefix. A slow stream must never delay acceptance.
pub type IncomingPipe = Task<'static, Pipe>;

/// A negotiated transport. Dropping an unfinished accept must leave the next stream available.
/// Return a terminal error when the connection closes, including when there are no open streams.
pub trait Duplex: Transport {
    fn side(&self) -> Side;
    fn accept(&self) -> Task<'_, IncomingPipe>;
    /// Wake pending accepts and I/O. The host still owns the endpoint or child process.
    fn close(&self);
}

#[must_use]
pub struct ConnectionBuilder<P> {
    transport: Arc<dyn Duplex>,
    router: Option<Router>,
    limits: Limits,
    send: Compression,
    profile: PhantomData<fn() -> P>,
}

/// Keep this owner alive for the lifetime of the connection. Clients share its outgoing session.
#[must_use]
pub struct Connection<P> {
    session: Session,
    active: Active,
    ended: watch::Receiver<Option<Error>>,
    profile: PhantomData<fn() -> P>,
}

impl<P: Profile> Connection<P> {
    pub fn builder(transport: impl Duplex) -> ConnectionBuilder<P> {
        ConnectionBuilder {
            transport: Arc::new(transport),
            router: None,
            limits: Limits::default(),
            send: Compression::Plain,
            profile: PhantomData,
        }
    }

    pub fn client<D: Direction<Profile = P>>(&self) -> Result<Client> {
        let spec = D::spec();
        if spec.profile != Some(P::WIRE) {
            return Err(Error::Incompatible);
        }
        if spec.caller.is_some_and(|side| side != self.active.transport.side()) {
            return Err(Error::Unauthorized);
        }
        Ok(Client::new(spec, self.session.clone()))
    }

    pub fn peer(&self) -> Vec<u8> {
        self.active.peer()
    }

    /// End this session permanently, including any watches waiting for a new transport.
    pub fn close(&self, reason: Error) {
        self.active.stop(reason);
        self.session.end(reason);
    }

    /// Whether the current transport has stopped locally. A false result says nothing about the peer's
    /// liveness. Await [`Self::closed`] for incoming exchanges to finish.
    pub fn is_stopped(&self) -> bool {
        self.active.stopped.borrow().is_some()
    }

    /// Wait for the accept loop and its incoming exchanges to finish. The first close reason wins.
    pub async fn closed(&self) -> Error {
        let mut ended = self.ended.clone();
        ended.wait_for(Option::is_some).await.ok().and_then(|reason| *reason).unwrap_or(Error::Disconnected)
    }

    /// Only the host knows whether authority and history are continuous. Supply a freshly authorized
    /// router and sending policy. Existing watches follow the session, pending calls stay on the old link.
    pub fn replace(&mut self, next: ConnectionBuilder<P>) -> Result<()> {
        let limits = next.limits();
        if limits != self.session.limits || self.active.transport.side() != next.transport.side() {
            return Err(Error::Incompatible);
        }
        let executor = self.session.executor.as_ref().ok_or(Error::Unavailable)?;
        let (active, server) = next.bind(limits)?;
        self.session.replace(active.clone())?;
        self.active.stop(Error::Disconnected);
        self.ended = active.drive(executor, server, limits);
        self.active = active;
        Ok(())
    }
}

impl<P> Drop for Connection<P> {
    fn drop(&mut self) {
        self.active.stop(Error::Disconnected);
        self.session.end(Error::Disconnected);
    }
}

impl<P: Profile> ConnectionBuilder<P> {
    /// Without a router the peer cannot initiate calls.
    pub fn serve(mut self, router: Router) -> Self {
        self.router = Some(router);
        self
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The profile fixes what we can read. Local policy selects what we send.
    pub fn with_compression(mut self, send: Compression) -> Self {
        self.send = send;
        self
    }

    fn limits(&self) -> Limits {
        // Reserve space for the CBOR enum, variant, field map and byte-string length.
        const PAGE_ENVELOPE: usize = 9;
        let mut limits = self.limits;
        limits.frame_bytes = limits.frame_bytes.min(P::WIRE.frame_bytes());
        limits.page_bytes = limits.page_bytes.min(limits.frame_bytes.saturating_sub(PAGE_ENVELOPE));
        limits
    }

    fn bind(self, limits: Limits) -> Result<(Active, Option<Server>)> {
        let wire = P::WIRE;
        if self.transport.protocol() != Some(wire.id().as_bytes())
            || self.send == Compression::Zstd && !wire.accepts_zstd()
        {
            return Err(Error::Incompatible);
        }
        if let Some(router) = &self.router {
            if router.spec.profile != Some(wire) {
                return Err(Error::Incompatible);
            }
            if router.spec.caller == Some(self.transport.side()) {
                return Err(Error::Unauthorized);
            }
        }
        let active = Active {
            transport: self.transport,
            send: self.send,
            receive: if wire.accepts_zstd() { Compression::Zstd } else { Compression::Plain },
            stopped: watch::channel(None).0,
        };
        Ok((active, self.router.map(|router| Server::new(router, limits))))
    }

    pub fn start(self) -> Result<Connection<P>> {
        self.start_on(Handle::try_current().map_err(|_| Error::Unavailable)?)
    }

    pub fn start_on(self, executor: Handle) -> Result<Connection<P>> {
        let limits = self.limits();
        let (active, server) = self.bind(limits)?;
        let ended = active.drive(&executor, server, limits);
        let session = Session::with_executor(active.clone(), limits, executor);
        Ok(Connection { session, active, ended, profile: PhantomData })
    }
}

#[derive(Clone)]
struct Active {
    transport: Arc<dyn Duplex>,
    send: Compression,
    receive: Compression,
    stopped: watch::Sender<Option<Error>>,
}

impl Transport for Active {
    fn peer(&self) -> Vec<u8> {
        self.transport.peer()
    }

    fn protocol(&self) -> Option<&[u8]> {
        self.transport.protocol()
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            if let Some(reason) = *self.stopped.borrow() {
                return Err(reason);
            }
            Ok(self.transport.open().await?.framing(self.send, self.receive))
        })
    }
}

impl Active {
    fn stop(&self, reason: Error) {
        if self.stopped.send_if_modified(|current| {
            if current.is_some() {
                return false;
            }
            *current = Some(reason);
            true
        }) {
            self.transport.close();
        }
    }

    fn drive(&self, executor: &Handle, server: Option<Server>, limits: Limits) -> watch::Receiver<Option<Error>> {
        let (done, ended) = watch::channel(None);
        let active = self.clone();
        executor.spawn(async move {
            let reason = Arrivals::Negotiated(&active).dispatch(server, limits).await;
            active.stop(reason);
            let terminal = *active.stopped.borrow();
            done.send_replace(terminal);
        });
        ended
    }
}

impl Server {
    /// A multiplexer with the original, unprofiled preface supplies ready pipes.
    pub async fn serve_pipes(self, pipes: mpsc::Receiver<Pipe>) {
        let limits = self.limits;
        Arrivals::Ready(pipes).dispatch(Some(self), limits).await;
    }
}

enum Arrivals<'a> {
    Ready(mpsc::Receiver<Pipe>),
    Negotiated(&'a Active),
}

impl Arrivals<'_> {
    async fn next(&mut self) -> Result<IncomingPipe> {
        match self {
            Self::Ready(pipes) => {
                let pipe = pipes.recv().await.ok_or(Error::Disconnected)?;
                Ok(Box::pin(std::future::ready(Ok(pipe))))
            }
            Self::Negotiated(active) => {
                let mut stopped = active.stopped.subscribe();
                tokio::select! {
                    biased;
                    reason = stopped.wait_for(Option::is_some) => {
                        Err(reason.ok().and_then(|reason| *reason).unwrap_or(Error::Disconnected))
                    }
                    incoming = active.transport.accept() => incoming,
                }
            }
        }
    }

    async fn dispatch(mut self, server: Option<Server>, limits: Limits) -> Error {
        let mut tasks = JoinSet::new();
        let capacity = limits.calls.saturating_mul(2).saturating_add(limits.watches).max(1);
        let reason = loop {
            tokio::select! {
                biased;
                Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
                incoming = self.next() => {
                    let incoming = match incoming {
                        Ok(incoming) => incoming,
                        Err(reason) => break reason,
                    };
                    let Some(server) = server.clone() else { continue };
                    if tasks.len() < capacity {
                        let framing = match &self {
                            Self::Ready(_) => None,
                            Self::Negotiated(active) => Some((active.send, active.receive)),
                        };
                        tasks.spawn(async move {
                            if let Ok(Ok(mut pipe)) = tokio::time::timeout(limits.io_timeout, incoming).await {
                                if let Some((send, receive)) = framing {
                                    pipe = pipe.framing(send, receive);
                                }
                                let _ = server.serve(pipe).await;
                            }
                        });
                    }
                }
            }
        };
        tasks.shutdown().await;
        reason
    }
}
