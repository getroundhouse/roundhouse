use std::time::Duration;

use client_endpoint::{ClientEndpoint, ClientKey, DialError, not_listed};

use crate::support::Stack;

/// What the hub's own tests of the handshake and of the list can't show: the hub binding the endpoint as it starts, and
/// the hub that follows serving the same client.
#[test]
fn a_client_lists_its_key_and_the_hub_serves_it_over_iroh() {
    let mut stack = Stack::start();
    let paths = stack.paths();

    let client = local_hub::connect_dialed(&paths, "test").unwrap();

    assert_eq!(client.hub_version(), protocol::this_build!().version());
    assert_eq!(client.hub_status().unwrap().pid, stack.hub_pid());
    assert!(client.hub_on_this_machine());
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap();
    assert!(list.lines().any(|line| line.ends_with(" cli")), "{list:?}");

    // A hub that comes up again, where its address file says, serves the same client by the key it listed.
    drop(client);
    stack.restart_hub();
    let again = local_hub::connect_dialed(&paths, "test").unwrap();
    assert_eq!(again.hub_status().unwrap().pid, stack.hub_pid());
}

/// A client whose key is on no list isn't served, though it's the hub's user's, since it hasn't said so in the one
/// place only that user can.
#[tokio::test]
async fn a_client_that_hasnt_listed_its_key_is_refused() {
    let stack = Stack::start();
    let paths = stack.paths();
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

/// Such a client can still use the hub, and, across a break, check, stop and restart it, as
/// `docs/principles/versions.md` says.
#[test]
fn a_client_that_knows_only_the_socket_is_still_served_there() {
    let stack = Stack::start();
    let paths = stack.paths();

    let client = client_core::Connection::connect(&paths.socket, "test").unwrap();

    assert_eq!(client.hub_status().unwrap().pid, stack.hub_pid());
    assert_eq!(local_hub::admin(&paths).unwrap().status().unwrap().pid, stack.hub_pid());
}

/// The hub's list names the client that holds the key, whatever the connection is for, so the command line's key isn't
/// listed as `admin` because its first command was `hub status`.
#[test]
fn a_client_on_the_hubs_machine_reaches_a_hub_with_an_endpoint_over_iroh_and_is_listed_as_itself() {
    let stack = Stack::start();
    let paths = stack.paths();

    let admin = local_hub::admin(&paths).unwrap();
    let client = local_hub::connect_local(&paths, "onthismachine").unwrap();

    assert_eq!(admin.status().unwrap().pid, stack.hub_pid());
    assert_eq!(client.hub_status().unwrap().pid, stack.hub_pid());
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap();
    assert_eq!(list.lines().count(), 1, "one key: {list:?}");
    assert!(list.lines().all(|line| line.ends_with(" cli")), "listed as the client it is: {list:?}");
}

/// A connection over UDP gets no end of file when its hub is killed, so the client learns it from the hub's lock, which
/// the system lets go of as the process ends, rather than once the connection idles out.
#[test]
fn a_client_over_iroh_learns_at_once_that_a_killed_hub_has_gone() {
    let mut stack = Stack::start();
    let client = local_hub::connect_dialed(&stack.paths(), "test").unwrap();
    assert!(!client.is_disconnected());

    stack.kill_hub();

    let within = std::time::Duration::from_secs(5);
    assert!(waiting::thread::up_to(within, || client.is_disconnected()), "the client didn't find the hub gone");
}
