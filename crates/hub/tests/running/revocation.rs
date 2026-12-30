use std::time::{Duration, Instant};

use client_endpoint::{ClientKey, Route};
use protocol::client::projects::ProjectsClient;
use protocol::pairing::PairingLink;

use super::{Running, WITHIN};
use crate::Paired;

#[tokio::test(flavor = "multi_thread")]
async fn project_names_are_forgotten_on_a_live_revocation_or_a_refused_reconnect() {
    use client_core::link::{Link, LinkState, Waits};

    let running = Running::start().await;
    let key = ClientKey::make();
    let pairing = running.local.pairing_start().unwrap();
    let first = client_dial::pair(&running.runtime, &pairing.link, &key, Route::Any, "Desktop").unwrap();
    let connection = client_dial::connect(&running.runtime, &first, &key, Route::Any, "test").unwrap();
    let live = client_core::Hub::caught_up_on(&connection);
    let live_names = client_core::ListWatch::new(live.client::<ProjectsClient>().summaries());
    let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));
    let device = |hub| Paired { runtime: running.runtime.clone(), hub, key: key.clone() };
    let link = Link::start_waiting(device(Some(first.clone())), waits);
    let hub = link.hub();
    waiting::thread::until(WITHIN, "never caught up", || hub.caught_up());
    let names = client_core::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let initial = names.wait_through(protocol::model::Rev::default(), Instant::now() + WITHIN).unwrap();
    live_names.wait_through(initial.through, Instant::now() + WITHIN).unwrap();

    link.connect_with(device(None));
    waiting::thread::until(WITHIN, "the link to go offline", || matches!(link.state(), LinkState::Stopped(_)));
    running.local.device_revoke(&protocol::model::DeviceId::from(key.public())).unwrap();
    // No reconnect or refused handshake can tell this reader that its key was revoked.
    waiting::thread::until(WITHIN, "the live connection to forget the projects", || {
        live_names.current() == Err(rrpc::Error::Unauthorized)
    });
    let stale = names.current().unwrap().unwrap();
    assert!(!stale.fresh);
    assert_eq!(stale.value, initial);
    link.connect_with(device(Some(first)));
    waiting::thread::until(WITHIN, "the handshake to refuse the revoked key", || {
        names.current() == Err(rrpc::Error::Unauthorized) && matches!(link.state(), LinkState::Stopped(_))
    });
}

/// What's typed while the device is revoked is kept once it pairs again, which leaves its key as it was.
#[tokio::test(flavor = "multi_thread")]
async fn drafts_typed_while_a_device_is_revoked_are_kept_once_it_pairs_again() {
    use client_core::link::{Link, LinkState, Waits};
    use client_core::{DraftChange, DraftKey};
    use protocol::model::NewWorkspaceDraftToKeep;

    let running = Running::start().await;
    let key = ClientKey::make();
    let runtime = running.runtime.clone();
    let pair = |link: PairingLink, key: ClientKey| {
        let runtime = runtime.clone();
        tokio::task::spawn_blocking(move || client_dial::pair(&runtime, &link, &key, Route::Any, "Desktop").unwrap())
    };
    let first = pair(running.local.pairing_start().unwrap().link, key.clone()).await.unwrap();
    let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));
    let link =
        Link::start_waiting(Paired { runtime: runtime.clone(), hub: Some(first.clone()), key: key.clone() }, waits);
    let hub = link.hub();
    waiting::thread::until(WITHIN, "never caught up", || hub.caught_up());
    let old: protocol::client::hub::HubClient = hub.client();
    let drafts = hub.drafts();
    let names = client_core::ListWatch::new(hub.client::<ProjectsClient>().summaries());
    let initial = names.wait_through(protocol::model::Rev::default(), Instant::now() + WITHIN).unwrap();

    running.local.device_revoke(&protocol::model::DeviceId::from(key.public())).unwrap();
    waiting::thread::until(WITHIN, "the link to stop for a person", || matches!(link.state(), LinkState::Stopped(_)));
    assert_eq!(names.current(), Err(rrpc::Error::Unauthorized));
    let text = "Kept across re-pairing";
    drafts.set(DraftChange::NewWorkspace(NewWorkspaceDraftToKeep { text: text.into(), ..Default::default() }));
    waiting::thread::until(WITHIN, "the draft to be waiting for a hub", || drafts.unkept(&DraftKey::NewWorkspace));

    let second = pair(running.local.pairing_start().unwrap().link, key.clone()).await.unwrap();
    assert_eq!(first, second, "the same hub, the same device");
    link.connect_with(Paired { runtime, hub: Some(second), key });
    waiting::thread::until(WITHIN, "never caught up again", || hub.caught_up());
    names.wait_through(initial.through, Instant::now() + WITHIN).unwrap();
    assert!(old.status().snapshot().await.is_err());
    assert!(hub.client::<protocol::client::hub::HubClient>().status().snapshot().await.is_ok());
    waiting::thread::until(WITHIN, "the draft to be kept", || !drafts.unkept(&DraftKey::NewWorkspace));
    assert_eq!(running.local.records().unwrap().new_workspace_draft.unwrap().text, text);
}
