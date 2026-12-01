//! A client on the hub's machine dials its loopback endpoint and is admitted by its key, as
//! `docs/decisions/clients-dial-the-hub.md` says, against a real hub, which serves its socket as well.

use std::time::Duration;

use dialing::{ClientEndpoint, ConnectionError, client_list};

use crate::support::Stack;

/// What the hub's own tests of the handshake and of the list can't show: a hub that binds the endpoint as it starts, a
/// client that lists itself and is served the whole protocol, as on the socket, and one that's served again by the hub
/// that follows it.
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
    let client = ClientEndpoint::bind(&dialing::ClientKey::make()).await.unwrap();
    let address_file = paths.data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    assert!(address_file.exists(), "the hub writes where its endpoint is as it starts");

    let refused = match client.dial(&address_file).await {
        Err(_) => true,
        Ok(dialed) => matches!(
            tokio::time::timeout(Duration::from_secs(5), dialed.connection.closed()).await,
            Ok(ConnectionError::ApplicationClosed(closed)) if closed.error_code == client_list::NOT_LISTED.into()
        ),
    };

    assert!(refused);
    let list = std::fs::read_to_string(&paths.authorized_clients).unwrap_or_default();
    assert!(!list.contains(&client.key()), "{list:?}");
}

/// A client of the build before this one knows only the socket, and a hub that serves clients over iroh still serves it
/// there, whole, so such a client can use it, and, across a break, check, stop and restart it, as
/// `docs/principles/versions.md` says. Such a client is a socket's, whichever hub it's for.
#[test]
fn a_client_that_knows_only_the_socket_is_still_served_there() {
    let stack = Stack::start();
    let paths = stack.paths();

    let client = client_core::Connection::connect(&paths.socket, "test").unwrap();

    assert_eq!(client.hub_status().unwrap().pid, stack.hub_pid());
    assert_eq!(local_hub::admin(&paths).unwrap().status().unwrap().pid, stack.hub_pid());
}

/// What a client on the hub's machine uses to reach its hub, which takes the endpoint where the hub has one. The hub's
/// list names the client that holds the key, whatever the connection is for, so the command line's key isn't listed as
/// `admin` because its first command was `hub status`.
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

/// A socket's end of file told a client at once that its hub had been killed, and a connection over UDP gets no such
/// signal, so the client learns it from the hub's lock, which the system lets go of as the process ends. Without it the
/// client would take the hub for there until its connection idled out, ten seconds on.
#[test]
fn a_client_over_iroh_learns_at_once_that_a_killed_hub_has_gone() {
    let mut stack = Stack::start();
    let client = local_hub::connect_dialed(&stack.paths(), "test").unwrap();
    assert!(!client.is_disconnected());

    stack.kill_hub();

    let within = std::time::Duration::from_secs(5);
    assert!(waiting::thread::up_to(within, || client.is_disconnected()), "the client didn't find the hub gone");
}
