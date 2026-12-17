use std::time::{Duration, Instant};

use client_endpoint::{ClientEndpoint, ClientKey, DialError, not_listed};

use crate::support::{TIMEOUT, TestDaemon};

/// What the hub's own tests of the handshake and of the list can't show: the hub binding the endpoint as it starts, and
/// the hub that follows serving the same client.
#[test]
fn a_client_lists_its_key_and_the_hub_serves_it_over_iroh() {
    let mut daemon = TestDaemon::start();
    let paths = daemon.paths();

    let client = local_hub::connect_local(&paths, "test").unwrap();

    assert_eq!(client.hub_version(), protocol::this_build!().version());
    assert_eq!(client.hub_status().unwrap().pid, daemon.hub_pid());
    assert!(client.hub_on_this_machine());
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap();
    assert!(list.lines().any(|line| line.ends_with(" cli")), "{list:?}");

    // A hub that comes up again, where its address file says, serves the same client by the key it listed.
    drop(client);
    daemon.restart_hub();
    let again = local_hub::connect_local(&paths, "test").unwrap();
    assert_eq!(again.hub_status().unwrap().pid, daemon.hub_pid());
}

/// A client whose key is on no list isn't served, though it's the hub's user's, since it hasn't said so in the one
/// place only that user can.
#[tokio::test]
async fn a_client_that_hasnt_listed_its_key_is_refused() {
    let daemon = TestDaemon::start();
    let paths = daemon.paths();
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    let address_file = paths.data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    assert!(address_file.exists(), "the hub writes where its endpoint is as it starts");

    let refused = match client.dial(&address_file).await {
        Err(e) => matches!(e, DialError::NotListed),
        Ok(dialed) => tokio::time::timeout(Duration::from_secs(5), dialed.connection.closed())
            .await
            .is_ok_and(|closed| not_listed(&closed)),
    };

    assert!(refused);
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap_or_default();
    assert!(!list.contains(&client.key()), "{list:?}");
}

/// The hub's list names the client that holds the key, whatever the connection is for, so the command line's key isn't
/// listed as `admin` because its first command was `hub status`.
#[test]
fn a_client_on_the_hubs_machine_reaches_a_hub_with_an_endpoint_over_iroh_and_is_listed_as_itself() {
    let daemon = TestDaemon::start();
    let paths = daemon.paths();

    let admin = local_hub::admin(&paths).unwrap();
    let client = local_hub::connect_local(&paths, "onthismachine").unwrap();

    assert_eq!(admin.status().unwrap().pid, daemon.hub_pid());
    assert_eq!(client.hub_status().unwrap().pid, daemon.hub_pid());
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap();
    assert_eq!(list.lines().count(), 1, "one key: {list:?}");
    assert!(list.lines().all(|line| line.ends_with(" cli")), "listed as the client it is: {list:?}");
}

/// A connection over UDP gets no end of file when its hub is killed, so the client learns it from the hub's lock, which
/// the system lets go of as the process ends, rather than once the connection idles out.
#[test]
fn a_client_over_iroh_learns_at_once_that_a_killed_hub_has_gone() {
    let mut daemon = TestDaemon::start();
    let client = local_hub::connect_local(&daemon.paths(), "test").unwrap();
    assert!(!client.is_disconnected());

    daemon.kill_hub();

    let within = std::time::Duration::from_secs(5);
    assert!(waiting::thread::up_to(within, || client.is_disconnected()), "the client didn't find the hub gone");
}

#[test]
fn performance_stats_measure_both_connections_to_the_local_hub_in_one_round() {
    let daemon = TestDaemon::start();
    let window = daemon.hub();
    let hub = window.hub();
    let watching = hub.watch_requests();
    let reading = hub.network();
    assert!(reading.connected);
    let before = reading.network.unwrap();
    assert!(before.direct.is_none() && before.relay.is_none());
    assert_eq!(before.path, Some(client_core::diagnostics::Path::Loopback));
    assert!(before.rtt.is_some());
    // A desktop view polls the generated read outside the dialer's runtime.
    assert!(tokio::runtime::Handle::try_current().is_err());
    let until = Instant::now() + TIMEOUT;
    let status = rrpc::Pending::new(until, Box::pin(hub.status().unwrap().snapshot())).wait().unwrap();
    let watch = rrpc::Pending::new(until, Box::pin(hub.status().unwrap().watch())).wait().unwrap();
    assert_eq!(status.hub_version, hub.hub_version());
    assert_eq!(watch.initial.hub_version, status.hub_version);
    assert!(watch.ready());
    let app = hub.network().network.unwrap();
    assert!(app.received > before.received && app.sent > before.sent);
    hub.ask(protocol::client::devices::DeviceList).wait().unwrap();
    let next = hub.network();
    assert_eq!(next.round, reading.round);
    let after = next.network.unwrap();
    assert!(after.received > app.received && after.sent > app.sent);
    let call = watching.completed().into_iter().find(|c| c.name == "DeviceList").unwrap();
    assert_eq!(
        call.elapsed,
        call.queued.unwrap() + call.first_byte.unwrap() + call.download.unwrap() + call.decode.unwrap()
    );
    assert!(!call.timeout && !call.retry);
}

#[test]
fn admin_restart_exits_for_the_service_manager_and_releases_the_lock() {
    let mut daemon = TestDaemon::start();
    daemon.stop_hub();
    daemon.start_hub_with(&["--service"]);
    let admin = local_hub::admin(&daemon.paths()).unwrap();
    let status = admin.status().unwrap();
    assert!(status.keeps_workers);
    assert_eq!(status.pid, daemon.hub_pid());
    assert_eq!(admin.restart().unwrap(), client_core::Restart::Exited);
    assert_eq!(daemon.hub.take().unwrap().wait().unwrap().code(), Some(75));
    daemon.start_hub();
    assert_ne!(daemon.hub_pid(), status.pid);
}
