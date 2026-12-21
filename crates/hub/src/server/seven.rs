use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::client::v7::ClientToHub;
use rrpc::{Link, Request};
use rrpc_runtime::{Limits, Pipe, Server, Session, Transport};
use tokio::io::{duplex, split};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

/// What an in-memory Client 7 test link does with a unary call (`Link::enqueue`).
pub enum SevenAction {
    Forward,
    LoseReply,
    Unsupported,
    HoldForever,
    Reply(Vec<u8>),
}

struct InMemory {
    server: Server,
    _revoke: watch::Sender<bool>,
}

impl Transport for InMemory {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (client, hub) = duplex(4096);
            let (read, write) = split(hub);
            let server = self.server.clone();
            tokio::spawn(async move {
                let _ = server.serve(Pipe::new(write, read)).await;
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

    /// Like [`Self::seven_allowing`], also intercepting unary Client 7 calls before they reach the server.
    pub fn seven_with<F: Future<Output = bool> + Send + 'static>(
        self: &Arc<Self>,
        key: &str,
        executor: Handle,
        allow: impl Fn(&Request) -> F + Send + Sync + 'static,
        intercept: impl Fn(&Request) -> SevenAction + Send + Sync + 'static,
    ) -> rrpc::Client {
        let limits = Limits::default();
        let (access, revoke) = ClientAccess::for_test(key);
        let activity = self.updates.clients.connection().reports.clone();
        let service = Service { hub: self.clone(), access, limits, paired: None, activity };
        let streams = InMemory { server: Server::new(ClientToHub::server(service), limits), _revoke: revoke };
        ClientToHub::client(Filtered { session: Session::with_executor(streams, limits, executor), allow, intercept })
    }
}

struct Filtered<F, I> {
    session: Session,
    allow: F,
    intercept: I,
}

impl<F, A, I> Link for Filtered<F, I>
where
    F: Fn(&Request) -> A + Send + Sync + 'static,
    A: Future<Output = bool> + Send + 'static,
    I: Fn(&Request) -> SevenAction + Send + Sync + 'static,
{
    fn enqueue(&self, request: Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        let deadline = request.deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(60));
        match (self.intercept)(&request) {
            SevenAction::Unsupported => Err(rrpc::Error::Unsupported),
            SevenAction::Forward => self.session.enqueue(request),
            SevenAction::LoseReply => {
                let sent = self.session.enqueue(request)?;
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
        }
    }

    fn exchange(&self, request: Request) -> rrpc::Task<'_, rrpc::Opening> {
        Box::pin(async move {
            if !(self.allow)(&request).await {
                return Err(rrpc::Error::Unauthorized);
            }
            self.session.exchange(request).await
        })
    }
}
