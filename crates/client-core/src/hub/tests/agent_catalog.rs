use protocol::client::ClientRequest;
use protocol::client::agent_catalog::Catalog;
use protocol::client::v7::ClientToHub;
use protocol::model::{AgentDescription, Rev};
use rrpc::{Error, Opening, Pending, Result, Task};

use super::stand_ins::{NEVER, Tries, doesnt_know, listing};
use crate::link::{Link, LinkState, Waits};
use crate::stand_in_hub::StandIn;
use crate::{Connection, Scheduled, Work};

struct CatalogRead {
    request: rrpc::Request,
    respond: flume::Sender<Result<Vec<u8>>>,
}

struct CatalogPeer(flume::Sender<CatalogRead>);

impl rrpc::Link for CatalogPeer {
    fn enqueue(&self, _: rrpc::Request) -> Result<Pending<Vec<u8>>> {
        panic!("unexpected command")
    }

    fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
        let send = self.0.clone();
        Box::pin(async move {
            let (respond, response) = flume::bounded(1);
            send.send(CatalogRead { request, respond }).unwrap();
            let initial = response.recv_async().await.unwrap()?;
            Ok(Opening::Accepted { initial, through: 1, next: None })
        })
    }
}

#[expect(clippy::unnecessary_wraps, reason = "matches the fallible Scheduler signature of use_client_seven")]
fn schedule(mut work: Work) -> std::io::Result<Scheduled> {
    struct ThreadWaker(std::thread::Thread);
    impl std::task::Wake for ThreadWaker {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }
    std::thread::spawn(move || {
        let waker = std::task::Waker::from(std::sync::Arc::new(ThreadWaker(std::thread::current())));
        let mut cx = std::task::Context::from_waker(&waker);
        while work.as_mut().poll(&mut cx).is_pending() {
            std::thread::park();
        }
    });
    Ok(Box::new(()))
}

fn encoded_catalog(agents: Vec<AgentDescription>) -> Result<Vec<u8>> {
    rrpc::encode(Catalog {
        preferences: None,
        through: Rev::new(1),
        agents,
        entries: Vec::new(),
        defaults: Vec::new(),
        availability: None,
    })
}

fn open() -> (Connection, flume::Receiver<CatalogRead>, flume::Receiver<ClientRequest>) {
    let (connection, control) = StandIn::default()
        .dialed_as("phone")
        .connect_pipe("test", |request| {
            if let ClientRequest::Subscribe(start) = request {
                return listing(&start);
            }
            doesnt_know()
        })
        .unwrap();
    let (send, reads) = flume::unbounded();
    connection.use_client_seven(ClientToHub::client(CatalogPeer(send)), schedule).unwrap();
    (connection, reads, control)
}

#[test]
fn a_late_catalog_cannot_populate_or_stop_a_replacement_connection() {
    let old = encoded_catalog(vec![protocol::fixtures::claude()]);
    for (answer, unavailable) in
        [(old, Err(Error::Unsupported)), (Err(Error::Unauthorized), encoded_catalog(Vec::new()))]
    {
        let (first, original, _) = open();
        let (second, replacement, control) = open();
        let tries = Tries::of(vec![Ok(first.clone()), Ok(second)]);
        let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
        let hub = link.hub();
        let late = original.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(late.request.method.name, "AgentCatalog.current");

        link.connect_now();
        waiting::thread::wait("the first connection stayed open", || first.is_disconnected());
        late.respond.send(answer).unwrap();
        let read = replacement.recv_timeout(waiting::LIMIT).unwrap();

        let records = hub.records().unwrap();
        assert!(!hub.caught_up());
        assert!(records.snapshot().agents().described().is_empty());
        read.respond.send(unavailable).unwrap();
        waiting::thread::wait("an unavailable catalog blocked the records", || hub.caught_up());
        assert!(records.connected());
        assert!(records.snapshot().agents().described().is_empty());
        assert!(!control.try_iter().any(|request| request == ClientRequest::AgentList));
        assert!(replacement.is_empty());
    }
}

#[test]
fn a_revoked_device_cannot_become_ready_with_an_empty_catalog() {
    let (connection, queries, control) = open();
    let tries = Tries::of(vec![Ok(connection)]);
    let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
    let read = queries.recv_timeout(waiting::LIMIT).unwrap();

    read.respond.send(Err(Error::Unauthorized)).unwrap();

    waiting::thread::wait("revocation did not stop startup", || matches!(link.state(), LinkState::Stopped(_)));
    assert!(!link.hub().caught_up());
    assert!(!control.try_iter().any(|request| request == ClientRequest::AgentList));
}
