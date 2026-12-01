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
    assert!(list.lines().any(|line| line.ends_with(" test")), "{list:?}");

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
/// there, whole, so such a client can use it, and check it, as `docs/principles/versions.md` needs.
#[test]
fn a_client_that_knows_only_the_socket_is_still_served_there() {
    let stack = Stack::start();
    let paths = stack.paths();

    let client = client_core::Connection::connect(&paths.socket, "test").unwrap();

    assert_eq!(client.hub_status().unwrap().pid, stack.hub_pid());
    assert_eq!(client_core::HubAdmin::connect(&paths.socket).unwrap().status().unwrap().pid, stack.hub_pid());
}
