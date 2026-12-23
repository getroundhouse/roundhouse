use std::sync::Arc;

use client_core::Connection;
use protocol::client::updates::{Check, HubUpdatesClient, Reading};
use protocol::dialing::ClientProtocol;
use tokio::time::timeout;

use super::dual_client::{Listener, WITHIN};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_update_read_is_finite_and_the_shared_watch_follows_only_the_authorized_connection() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let dial = listener.dial();
    let pair = listener.pair().await;
    let first = timeout(WITHIN, dial).await.unwrap().unwrap().unwrap();
    let view = client_core::Hub::caught_up_on(&first);
    let round = view.round();
    let initial = first.start(Connection::update_status).recv().await.unwrap();
    assert_eq!(initial.check, Check::NotManaged);
    assert_eq!(listener.hub.updates.readers(), 0);
    let card = view.watch(|api: HubUpdatesClient| api.current());
    let menu = view.watch(|api: HubUpdatesClient| api.current());
    waiting::task::until(WITHIN, "one watch", || {
        card.current().unwrap().is_some_and(|s| s.fresh && *s.value == initial)
    })
    .await;
    assert_eq!(listener.hub.updates.readers(), 1);
    assert!(Arc::ptr_eq(&card.current().unwrap().unwrap().value, &menu.current().unwrap().unwrap().value));

    listener.hub.seed_hub_update(Check::Checked(Reading { at_ms: 41, version: Some("1.0.1".into()) }), None);
    waiting::task::until(WITHIN, "the original offer", || {
        menu.updates().is_some_and(|s| s.check.offered() == Some("1.0.1"))
    })
    .await;
    pair[0].close(0u32.into(), b"lost");
    waiting::task::until(WITHIN, "stale after disconnect", || {
        first.is_disconnected() && card.current().unwrap().is_some_and(|s| !s.fresh)
    })
    .await;
    assert!(menu.updates().is_none());
    listener.empty().await;

    // A replacement hub can offer the same release. Only a fresh choice can start its download.
    let other = tempfile::tempdir().unwrap();
    let listener = Listener::new(other.path(), ClientProtocol::SUPPORTED).await;
    listener.hub.updates.read_from(crate::UpdateFeed::unserved(), "1.0.0", other.path().join("service"));
    listener.hub.seed_hub_update(Check::Checked(Reading { at_ms: 42, version: Some("1.0.1".into()) }), None);
    let dial = listener.dial();
    let _pair = listener.pair().await;
    let second = timeout(WITHIN, dial).await.unwrap().unwrap().unwrap();
    view.carry_on_to(&second);
    waiting::task::until(WITHIN, "new baseline", || {
        menu.current().unwrap().is_some_and(|s| s.fresh && *s.value == listener.hub.updates.current())
    })
    .await;
    assert_ne!(view.round(), round);
    let stale = view.send_on(round, |api: HubUpdatesClient| api.update());
    assert_eq!(stale.await.err(), Some(rrpc::Error::Disconnected));
    assert!(listener.hub.updates.current().attempt.is_none());
    assert_eq!(listener.hub.updates.readers(), 1);
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    listener.hub.revoke_device(&manager, listener.key.public().as_str().into()).await.unwrap();
    waiting::task::until(WITHIN, "forgot the offer", || {
        card.current().err() == Some(rrpc::Error::Unauthorized)
            && menu.current().err() == Some(rrpc::Error::Unauthorized)
    })
    .await;
    drop((first, second, view));
    listener.empty().await;
}
