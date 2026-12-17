use std::sync::Arc;

use protocol::client::v7::ClientToHub;
use rrpc::{Link, Request};
use rrpc_runtime::{Limits, Pipe, Server, Session, Transport};
use tokio::io::{duplex, split};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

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

    /// Refuse individual subscriptions at the in-memory link. The other methods still run on the real server.
    pub fn seven_allowing<F: Future<Output = bool> + Send + 'static>(
        self: &Arc<Self>,
        key: &str,
        executor: Handle,
        allow: impl Fn(&str) -> F + Send + Sync + 'static,
    ) -> rrpc::Client {
        let limits = Limits::default();
        let (access, revoke) = ClientAccess::for_test(key);
        let activity = self.updates.clients.connection().reports.clone();
        let service = Service { hub: self.clone(), access, limits, paired: None, activity };
        let streams = InMemory { server: Server::new(ClientToHub::server(service), limits), _revoke: revoke };
        ClientToHub::client(Filtered { session: Session::with_executor(streams, limits, executor), allow })
    }
}

struct Filtered<F> {
    session: Session,
    allow: F,
}

impl<F, A> Link for Filtered<F>
where
    F: Fn(&str) -> A + Send + Sync + 'static,
    A: Future<Output = bool> + Send + 'static,
{
    fn identity(&self, key: Option<Vec<u8>>) -> rrpc::Result<rrpc::OperationId> {
        self.session.identity(key)
    }

    fn enqueue(&self, request: Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
        self.session.enqueue(request)
    }

    fn exchange(&self, request: Request) -> rrpc::Task<'_, rrpc::Opening> {
        Box::pin(async move {
            if !(self.allow)(request.method.name).await {
                return Err(rrpc::Error::Unauthorized);
            }
            self.session.exchange(request).await
        })
    }
}
