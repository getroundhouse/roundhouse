use protocol::client::ClientRequest;
use protocol::client::v7::ClientToHub;
use rrpc::{Error, Reply};

use super::stand_ins::{NEVER, TIMEOUT, Tries, doesnt_know, listing};
use crate::Connection;
use crate::client::queries::{Peer, Query};
use crate::link::{Link, LinkState, Waits};
use crate::stand_in_hub::StandIn;

fn open() -> (Connection, flume::Receiver<Query>, flume::Receiver<ClientRequest>) {
    let (connection, control) = StandIn::default()
        .dialed_as("phone")
        .connect_pipe("test", |request| {
            if let ClientRequest::Subscribe(start) = request {
                return listing(&start);
            }
            doesnt_know()
        })
        .unwrap();
    let (send, queries) = flume::unbounded();
    connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected subscription")).unwrap();
    (connection, queries, control)
}

#[test]
fn a_late_catalog_cannot_populate_or_stop_a_replacement_connection() {
    let old = rrpc::encode(Reply::new(vec![protocol::fixtures::claude()]));
    for (answer, unavailable) in [(old, Err(Error::Unsupported)), (Err(Error::Unauthorized), Ok(Vec::new()))] {
        let (first, original, _) = open();
        let (second, replacement, control) = open();
        let tries = Tries::of(vec![Ok(first.clone()), Ok(second)]);
        let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER));
        let hub = link.hub();
        let late = original.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(late.request.method.name, "AgentCatalog.agent_list");

        link.connect_now();
        waiting::thread::until(TIMEOUT, "the first connection stayed open", || first.is_disconnected());
        late.respond.send(answer).unwrap();
        let read = replacement.recv_timeout(TIMEOUT).unwrap();

        let records = hub.records().unwrap();
        assert!(!hub.caught_up());
        assert!(records.snapshot().agents().described().is_empty());
        read.respond.send(unavailable).unwrap();
        waiting::thread::until(TIMEOUT, "an unavailable catalog blocked the records", || hub.caught_up());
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
    let read = queries.recv_timeout(TIMEOUT).unwrap();

    read.respond.send(Err(Error::Unauthorized)).unwrap();

    waiting::thread::until(TIMEOUT, "revocation did not stop startup", || {
        matches!(link.state(), LinkState::Stopped(_))
    });
    assert!(!link.hub().caught_up());
    assert!(!control.try_iter().any(|request| request == ClientRequest::AgentList));
}
