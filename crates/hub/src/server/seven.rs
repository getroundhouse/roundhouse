use std::sync::Arc;

use protocol::client::v7::ClientToHub;
use rrpc_runtime::{Limits, Pipe, Server, Session, Transport};
use tokio::io::{duplex, split};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

struct InMemory(Server);

impl Transport for InMemory {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (client, hub) = duplex(4096);
            let (read, write) = split(hub);
            let server = self.0.clone();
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
        let limits = Limits::default();
        let access = ClientAccess { key: key.into(), revoked: watch::channel(false).1 };
        let activity = self.updates.clients.connection().reports.clone();
        let service = Service { hub: self.clone(), access, limits, paired: None, activity };
        let streams = InMemory(Server::new(ClientToHub::server(service), limits));
        ClientToHub::client(Session::with_executor(streams, limits, executor))
    }
}
