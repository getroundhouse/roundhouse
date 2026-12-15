use std::time::Duration;

use client_core::Connection;
use client_endpoint::{ClientKey, Route};

use super::{Running, WITHIN};

// A device connected to several hubs at once, and pairing with one while connected to another, only through their
// relays, as `Route::RelaysOnly` says why. A relay passes a key's packets to the one endpoint that last took the key's
// place there, so a device dials every hub from one endpoint.

/// Well past an answer through a relay on this machine, which takes a few milliseconds.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

async fn paired(running: &Running, key: &ClientKey) -> client_dial::PairedHub {
    let (link, key) = (running.local.pairing_start().unwrap().link, key.clone());
    tokio::task::spawn_blocking(move || client_dial::pair(&link, &key, Route::RelaysOnly, "Desktop").unwrap())
        .await
        .unwrap()
}

async fn connected(hub: &client_dial::PairedHub, key: &ClientKey) -> Connection {
    let (hub, key) = (hub.clone(), key.clone());
    tokio::task::spawn_blocking(move || client_dial::connect(&hub, &key, Route::RelaysOnly, "desktop").unwrap())
        .await
        .unwrap()
}

/// Whether the hub answers on `connection` in [`ANSWERS_WITHIN`]. Another thread asks, which is left behind if the
/// hub never answers, since a runtime waits for its blocking tasks as it ends.
fn answers(connection: &Connection) -> bool {
    let (connection, (answered, answer)) = (connection.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || answered.send(connection.hub_status().is_ok()));
    answer.recv_timeout(ANSWERS_WITHIN).unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_can_stop_the_hub_and_manage_devices() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let device = connected(&paired(&running, &key).await, &key).await;

    // The client accepts a disconnect during shutdown. Check separately that the hub actually exited.
    let requests = std::thread::spawn(move || {
        device.pairing_start().unwrap();
        device.hub_status().unwrap();
        device.hub_shutdown().unwrap();
    });
    waiting::task::until(WITHIN, "the paired device's requests never finished", || requests.is_finished()).await;
    requests.join().unwrap();
    running.stopped();
}

/// Whether the second hub is on the first's relay or its own relay, the device stays connected to both.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_connected_to_a_hub_stays_so_as_it_pairs_with_and_connects_to_another() {
    for same_relay in [true, false] {
        let first = Running::start().await;
        let second = if same_relay { first.beside() } else { Running::start().await };
        let key = ClientKey::make();
        let on_first = connected(&paired(&first, &key).await, &key).await;

        let on_second = connected(&paired(&second, &key).await, &key).await;

        assert!(answers(&on_first), "the first hub stopped answering, on the same relay: {same_relay}");
        assert!(answers(&on_second), "the second hub didn't answer, on the same relay: {same_relay}");
        for (connection, hub) in [(&on_first, &first), (&on_second, &second)] {
            let (_, network) = client_core::Hub::caught_up_on(connection).network();
            let network = network.unwrap();
            assert_eq!(network.path, Some(client_core::diagnostics::Path::Relay));
            assert_eq!(network.relay.as_deref(), hub.url.strip_prefix("http://"));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_durable_draft_retry_on_a_second_connection_preserves_the_newer_draft() {
    use protocol::client::drafts::NewWorkspaceDraftKeep;
    use protocol::model::NewWorkspaceDraftToKeep;

    let running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let draft = |text: &str| NewWorkspaceDraftKeep {
        draft: NewWorkspaceDraftToKeep { text: text.into(), ..Default::default() },
    };
    let first = connected(&hub, &key).await;
    let operation = first.prepare(draft("before")).unwrap();
    assert_eq!(first.call_prepared(&operation).unwrap().text, "before");
    drop(first);
    let other = Running::start().await;
    let elsewhere = connected(&paired(&other, &key).await, &key).await;
    assert!(matches!(elsewhere.call_prepared(&operation), Err(client_core::ClientError::Api(error))
        if error.code == protocol::client::ErrorCode::Unavailable));
    let second = connected(&hub, &key).await;
    let after = second.call(draft("after")).unwrap();
    assert_eq!(second.call_prepared(&operation).unwrap(), after);
    assert_eq!(after.text, "after");
}
