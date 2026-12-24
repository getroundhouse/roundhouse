use std::sync::Arc;

use protocol::client::v7::ClientToHub;
use rrpc_runtime::{Channel, Pipe, Server, Transport};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, duplex, split};
use tokio::sync::Notify;

use crate::server::rpc::Service;

pub(in crate::server) fn application_session(service: Service, pause: Option<Arc<Pause>>) -> rrpc_runtime::Session {
    let limits = service.limits;
    let server = Server::new(ClientToHub::server(service), limits);
    let mut session = rrpc_runtime::Session::new(ClientToHub::spec());
    session.authenticated(&Channel::new(Streams { server, pause }, limits)).unwrap();
    session
}

#[derive(Default)]
pub(in crate::server) struct Pause {
    pub(in crate::server) started: Notify,
    pub(in crate::server) resume: Notify,
}

struct Streams {
    server: Server,
    pause: Option<Arc<Pause>>,
}

impl Transport for Streams {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (client, hub) = duplex(128);
            let (read, write) = split(hub);
            let server = self.server.clone();
            tokio::spawn(async move {
                let _ = server.serve(Pipe::new(write, read)).await;
            });
            let (mut read, write) = split(client);
            let Some(pause) = self.pause.clone() else { return Ok(Pipe::new(write, read)) };
            let (mut forward, reader) = duplex(128);
            tokio::spawn(async move {
                let mut first = [0; 100];
                read.read_exact(&mut first).await.unwrap();
                forward.write_all(&first).await.unwrap();
                pause.started.notify_one();
                pause.resume.notified().await;
                let _ = tokio::io::copy(&mut read, &mut forward).await;
            });
            Ok(Pipe::new(write, reader))
        })
    }
}
