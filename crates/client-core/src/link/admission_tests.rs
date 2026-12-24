use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::hub::HubClient;
use protocol::client::v7::ClientToHub;

use super::tests::{NEVER, Tries, refused};
use crate::client::queries::{Peer, Query};
use crate::link::{Link, LinkState, Waits};
use crate::{ClientError, Connection, stand_in_hub};

fn application() -> (Connection, flume::Receiver<Query>) {
    let (send, requests) = flume::unbounded();
    (stand_in_hub::sending_to(ClientToHub::client(Peer(send))), requests)
}

#[test]
fn a_new_connector_requested_during_a_dial_discards_that_connection_before_it_can_publish() {
    let (first, requests) = application();

    let (link, client) = replace_during_dial(Ok(first.clone()), refused(ErrorCode::Unauthorized));

    assert!(first.is_disconnected());
    assert!(link.take_connected().is_none());
    assert!(!client.as_ref().same_session(&link.hub().client()), "the replacement refused this device");
    assert!(matches!(client.restart().enqueue(), Err(rrpc::Error::Unauthorized)));
    assert!(requests.is_empty());
}

#[test]
fn an_unauthorized_reply_to_a_superseded_dial_does_not_retire_the_session() {
    let (link, client) =
        replace_during_dial(Err(refused(ErrorCode::Unauthorized)), ClientError::NoKey("missing".into()));

    assert!(client.as_ref().same_session(&link.hub().client()));
}

fn replace_during_dial(first: Result<Connection, ClientError>, refusal: ClientError) -> (Link<Tries>, HubClient) {
    let original = Tries::of(vec![first]);
    let replacement = Tries::of(vec![Err(refusal)]);
    let held = original.next.lock();
    let link = Link::start_waiting(original.clone(), Waits::retrying(NEVER, NEVER));
    waiting::thread::wait("the first dial to start", || original.count() == 1);
    let client: HubClient = link.hub().client();
    assert!(matches!(client.restart().enqueue(), Err(rrpc::Error::Disconnected)));

    link.connect_with(replacement.clone());
    drop(held);

    waiting::thread::wait("the replacement to be refused", || matches!(link.state(), LinkState::Stopped(_)));
    assert_eq!(replacement.count(), 1);
    assert!(matches!(link.hub().client::<HubClient>().restart().enqueue(), Err(rrpc::Error::Disconnected)));
    (link, client)
}

#[test]
fn stopping_keeps_the_wire_alive_without_admitting_more_hub_commands() {
    let (connection, requests) = application();
    let tries = Tries::of(vec![Ok(connection.clone())]);
    let link = Link::start_waiting(tries, Waits::retrying(NEVER, NEVER).catching_up_within(Duration::ZERO));
    let hub = link.hub();
    let api: HubClient = hub.client();
    waiting::thread::wait("the link to select the wire", || link.take_connected().is_some());
    link.sync_for_test();
    assert!(matches!(link.state(), LinkState::CatchingUp));
    assert!(!hub.caught_up());
    let admitted = api.restart().enqueue().unwrap();
    let request = requests.try_recv().unwrap();

    let (stopping, started) = flume::bounded(1);
    let (finish, finished) = flume::bounded(1);
    link.connect_after(move |_| {
        stopping.send(()).unwrap();
        finished.recv_timeout(waiting::LIMIT).unwrap();
        Ok(())
    });
    started.recv_timeout(waiting::LIMIT).unwrap();

    assert!(!connection.is_disconnected());
    assert!(hub.drain_commands().is_some());
    assert!(matches!(api.restart().enqueue(), Err(rrpc::Error::Disconnected)));
    let status = rrpc::Pending::new(std::time::Instant::now() + waiting::LIMIT, Box::pin(api.status().snapshot()));
    assert!(matches!(status.wait(), Err(rrpc::Error::Disconnected)));
    request.respond.send(rrpc::encode(())).unwrap();
    assert_eq!(admitted.wait(), Ok(()));
    finish.send(()).unwrap();
    waiting::thread::wait("the replacement dial to fail", || matches!(link.state(), LinkState::Waiting(_)));
    assert!(connection.is_disconnected());
    assert!(matches!(api.restart().enqueue(), Err(rrpc::Error::Disconnected)));
    assert!(requests.is_empty());
}

#[test]
fn dropping_the_link_retires_its_clients_even_when_the_wire_is_held() {
    let (connection, requests) = application();
    let link = Link::start(Tries::of(vec![Ok(connection.clone())]));
    let hub = link.hub();
    let api: HubClient = hub.client();
    waiting::thread::wait("the link to select the wire", || link.take_connected().is_some());

    drop(link);
    waiting::thread::wait("the link thread to release the hub", || hub.alone());

    assert!(!connection.is_disconnected());
    assert!(matches!(api.restart().enqueue(), Err(rrpc::Error::Disconnected)));
    assert!(requests.is_empty());
}
