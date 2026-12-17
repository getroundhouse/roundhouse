//! Every frame it reads is checked to carry a revision on each record and observation, as [`super::revised`] says.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ClientRequest, ClientResponse, Hello, HubFrame, ReplyOutcome};
use protocol::frame;
use rrpc_runtime::Limits;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf};
use tokio::sync::watch;
use tokio::time::timeout;

use super::revised;
use crate::hub::{Hub, InUse};
use crate::incoming::{AdmittedClient, ClientAccess};
use crate::server::rpc::Service;

/// Long enough for anything here on a busy machine.
pub(in crate::server) const WAIT: Duration = Duration::from_secs(10);

pub(in crate::server) struct Connection {
    replies: Lines<BufReader<ReadHalf<DuplexStream>>>,
    frames: WriteHalf<DuplexStream>,
    /// What the hub has sent but replies, in order, as [`Connection::reply`] and [`Connection::until`] read it.
    pub(in crate::server) sent: Vec<HubFrame>,
}

impl Connection {
    pub(in crate::server) fn open(hub: &Arc<Hub>) -> Self {
        let (client, served) = tokio::io::duplex(1 << 16);
        let (read, write) = tokio::io::split(served);
        tokio::spawn(AdmittedClient::for_test(hub).serve_local(hub.clone(), read, write));
        let (replies, frames) = tokio::io::split(client);
        Self { replies: BufReader::new(replies).lines(), frames, sent: Vec::new() }
    }

    pub(in crate::server) async fn greeted(hub: &Arc<Hub>, version: u32) -> Self {
        let mut connection = Self::open(hub);
        let hello = ClientRequest::Hello(Hello {
            rrpc: protocol::client::Rrpc::default(),
            durable_retries_v1: false,
            streams: false,
            protocol_version: version,
            client: "test".into(),
            oldest_protocol_version: None,
            device: None,
        });
        let greeted = connection.reply(0, &hello).await;
        assert!(matches!(greeted, ReplyOutcome::Response(ClientResponse::Hello(_))), "{greeted:?}");
        connection
    }

    pub(super) async fn send(&mut self, line: &str, case: &str) -> Option<HubFrame> {
        // A hub that has closed the connection may no longer take it, which what it sends back says.
        let _ = self.frames.write_all(format!("{line}\n").as_bytes()).await;
        let next = timeout(WAIT, self.replies.next_line()).await;
        let next =
            next.unwrap_or_else(|_| panic!("{case}: the hub neither replied nor closed the connection")).unwrap();
        next.map(|line| revised::checked(frame::decode(line.as_bytes()).unwrap()))
    }

    pub(in crate::server) async fn reply(&mut self, id: u64, request: &ClientRequest) -> ReplyOutcome {
        self.write(id, request).await;
        self.reply_to(id).await
    }

    pub(in crate::server) async fn write(&mut self, id: u64, request: &ClientRequest) {
        let line = call(id, &serde_json::to_string(request).unwrap());
        self.frames.write_all(format!("{line}\n").as_bytes()).await.unwrap();
    }

    pub(super) async fn end_input(&mut self) {
        self.frames.shutdown().await.unwrap();
    }

    pub(in crate::server) async fn reply_to(&mut self, id: u64) -> ReplyOutcome {
        loop {
            match self.next().await {
                Some(HubFrame::Reply { id: answered, outcome }) if answered == id => return outcome,
                Some(frame) => self.sent.push(frame),
                None => panic!("the hub closed the connection"),
            }
        }
    }

    pub(in crate::server) async fn until(&mut self, what: &str, done: impl Fn(&[HubFrame]) -> bool) {
        while !done(&self.sent) {
            match self.next().await {
                Some(frame) => self.sent.push(frame),
                None => panic!("the hub closed the connection waiting for {what}, having sent {:#?}", self.sent),
            }
        }
    }

    pub(in crate::server) async fn until_closed(&mut self) {
        while let Some(frame) = self.next().await {
            self.sent.push(frame);
        }
    }

    async fn next(&mut self) -> Option<HubFrame> {
        let line = timeout(WAIT, self.replies.next_line()).await;
        let line = line.unwrap_or_else(|_| panic!("the hub sent nothing more, having sent {:#?}", self.sent)).unwrap();
        line.map(|line| revised::checked(frame::decode(line.as_bytes()).unwrap()))
    }
}

pub(super) fn call(id: u64, request: &str) -> String {
    format!(r#"{{"id":{id},"request":{request}}}"#)
}

/// The greeting of a client on [`unread_connection`], on the device its key names, asking the hub to keep the answer to
/// `operation_id`, if any.
pub(in crate::server) fn unread_greeting(operation_id: Option<&str>) -> crate::server::hello::Greeting {
    let device = protocol::model::ClientDevice { id: "key".into(), name: "test".to_string() };
    crate::server::hello::Greeting { operation_id: operation_id.map(Into::into), device }
}

pub(in crate::server) fn unread_connection() -> (Arc<crate::server::Connection>, watch::Sender<bool>) {
    use std::collections::HashMap;

    use parking_lot::Mutex;
    use tokio::sync::mpsc;

    let (access, revoke) = ClientAccess::for_test("key");
    let connection = Arc::new(crate::server::Connection {
        id: 0,
        access,
        feeds: std::sync::OnceLock::new(),
        frames: mpsc::channel(1).0,
        subscriptions: Mutex::new(HashMap::new()),
        closed: Arc::new(watch::Sender::new(false)),
        closer: crate::server::Closer::default(),
        in_use: crate::hub::ClientsInUse::default().connection(),
    });
    (connection, revoke)
}

pub(in crate::server) fn revocable_service(hub: Arc<Hub>, client: &InUse) -> (Service, watch::Sender<bool>) {
    let (access, revoke) = ClientAccess::for_test("phone");
    let service = Service { hub, access, limits: Limits::default(), activity: client.reports.clone(), paired: None };
    (service, revoke)
}
