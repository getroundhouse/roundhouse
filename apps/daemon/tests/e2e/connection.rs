#![cfg(test)]

use std::path::Path;
use std::time::Instant;

use client_core::{ClientError, Ended};
use protocol::client::{ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, Request};
use protocol::event::EventBody;
use protocol::model::Seq;

use crate::support::{
    Follower, RawConnection, TIMEOUT, TestDaemon, assert_gapless, terminate, wait_for_turn_end, wait_until,
};

/// A request no hub knows, as from a client newer than it.
struct FromANewerClient;

impl Request for FromANewerClient {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::Unknown
    }
}

/// What a hub does with each of a connection's first frames is tested in `crates/hub/src/server/tests.rs`. None of
/// these changes the hub, so they share one.
#[test]
fn a_real_hub_says_which_build_it_is_and_carries_on_past_what_it_refuses() {
    let daemon = TestDaemon::start();

    // The build: the daemon's, which was compiled with the same stamp as this test.
    let client = daemon.client();
    let build = protocol::this_build!().version();
    assert_eq!(client.hub_version(), build, "the build, from the hello");
    assert_eq!(client.hub_status().unwrap().hub_version, build, "the build, from the status");

    // A request it doesn't know, which a client can tell, on a connection that carries on.
    let refused = client.call(FromANewerClient).unwrap_err();
    assert!(refused.is_unsupported(), "a request it doesn't know: {refused}");
    client.hub_status().expect("the connection to carry on past a request it doesn't know");

    // A hello it refuses, from a client that can still see the hub on a new connection.
    let mut refused = RawConnection::open(&daemon);
    let hello = r#"{"method":"hello","client":"newer","protocol_version":9999}"#;
    let refusal = refused.ask(1, hello);
    assert!(matches!(&refusal, ReplyOutcome::Error(e) if e.code == ErrorCode::VersionMismatch), "a hello: {refusal:?}");
    let status = local_hub::admin(&daemon.paths()).unwrap().status().unwrap();
    assert_eq!(status.pid, daemon.hub_pid(), "the hub, after a refused hello");
    assert!(!status.on_demand, "this test daemon starts its hub by hand");
}

/// A client across a real break sends these as written, so a test can't build them from today's types.
#[test]
fn a_hub_shows_its_status_and_stops_without_a_hello() {
    let mut daemon = TestDaemon::start();
    let mut connection = RawConnection::open(&daemon);

    let status = connection.ask(1, r#"{"method":"hub_status"}"#);

    assert!(matches!(status, ReplyOutcome::Response(ClientResponse::HubStatus(s)) if s.pid == daemon.hub_pid()));
    let stopped = connection.ask_unless_closed(2, r#"{"method":"hub_shutdown"}"#);
    // It can stop before its reply gets out, which a client takes as done, as `Connection::hub_shutdown` does.
    assert!(matches!(stopped, None | Some(ReplyOutcome::Response(ClientResponse::Ok))), "{stopped:?}");
    daemon.hub.take().unwrap().wait().unwrap();
}

fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn only_this_user_can_reach_the_hub_or_read_its_data() {
    let daemon = TestDaemon::start_from_nothing();
    assert_eq!(mode(&daemon.path("home")), 0o700);
    assert_eq!(mode(&daemon.path("home/hub.db")), 0o600);
    // Created once there's something to write, and they must not be any looser. The hub admits whoever's key is in
    // the list of clients.
    let client = daemon.client();
    daemon.workspace(&client);
    assert_eq!(mode(&daemon.paths().authorized_clients), 0o600);
    assert_eq!(mode(&daemon.path("home/hub.db-wal")), 0o600);
}

#[test]
fn a_directory_the_user_pointed_us_at_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mut daemon = TestDaemon::start();
    daemon.kill_hub();
    let shared = daemon.path("shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = daemon.command();
    command.env("ROUNDHOUSE_HOME", &shared);
    let mut hub = command.spawn().unwrap();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(shared.to_str().unwrap().to_string()),
        protocol::paths::ENV_WORKSPACES => Some(daemon.path("workspaces").to_str().unwrap().to_string()),
        _ => None,
    })
    .unwrap();
    wait_until("the hub", || local_hub::connect_local(&paths, "test").is_ok());
    assert_eq!(mode(&shared), 0o755);
    assert_eq!(mode(&paths.authorized_clients), 0o600);
    assert_eq!(mode(&paths.database), 0o600);
    terminate(hub.id());
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
}

#[test]
fn dropping_a_client_really_disconnects_it() {
    let daemon = TestDaemon::start();
    let watcher = daemon.client();
    let count = || watcher.hub_status().unwrap().clients;
    // The client `TestDaemon::start` waits for the hub with may not have been seen to leave yet.
    wait_until("the hub to see the test daemon's own client leave", || count() == 1);
    let (_, session) = daemon.workspace(&watcher);

    let other = daemon.client();
    let _subscription = other.follow_session(&session.id, Seq::new(1)).unwrap();
    let clone = other.clone();
    assert_eq!(count(), 2);
    drop(other);
    assert_eq!(count(), 2, "a clone keeps it connected");
    drop(clone);
    wait_until("the hub to see the client leave", || count() == 1);
}

#[test]
fn dropping_a_subscription_stops_its_stream_but_not_the_connection() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let first = client.follow_session(&session.id, Seq::new(1)).unwrap();
    drop(first);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let second = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let mut follower = Follower::default();
    follower.drain_until(&second, "the whole log", |f| {
        f.events.iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. }))
    });
    assert_gapless(&follower.events);
}

#[test]
fn a_second_hub_refuses_to_start_and_leaves_the_first_alone() {
    let daemon = TestDaemon::start();
    let mut second = daemon.command().spawn().unwrap();
    wait_until("the second hub to exit", || !matches!(second.try_wait(), Ok(None)));
    assert!(!second.wait().unwrap().success());
    assert_eq!(daemon.client().hub_status().unwrap().pid, daemon.hub_pid());
}

#[test]
fn losing_the_hub_ends_a_subscription_with_a_clear_signal() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    daemon.kill_hub();
    let deadline = Instant::now() + TIMEOUT;
    while subscription.items.recv_timeout(deadline.saturating_duration_since(Instant::now())).is_ok() {}

    assert_eq!(subscription.ended(), Some(Ended::Disconnected));
    assert!(client.is_disconnected());
    assert!(matches!(client.hub_status().unwrap_err(), ClientError::Disconnected | ClientError::Io(_)));
}
