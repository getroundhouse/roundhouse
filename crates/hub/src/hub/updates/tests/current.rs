use std::time::Duration;

use fetching::serving::Reply;

use super::looking::{on, release, served};
use super::updating::{failed, found_update, start, told, under_way};

#[tokio::test]
async fn changing_or_withdrawing_the_offer_preserves_the_admitted_update_and_its_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (held, finish) = Reply::file("tampered").held_after(1);
    let (hub, _) = found_update(dir.path(), b"expected", held).await;
    let offered = hub.updates.current();
    start(&hub).await;
    let active = hub.updates.current();
    assert!(active.through > offered.through);
    assert_eq!(active.attempt, Some(under_way()));
    let changes = hub.updates.changes();
    start(&hub).await;
    assert_eq!(hub.updates.current(), active);
    assert!(!changes.has_changed().unwrap());

    let feed = served(&[release("0.1.10", true)], None);
    hub.look_for_update(&on(feed.clone(), "0.1.10", dir.path()), Duration::ZERO).await;
    let withdrawn = hub.updates.current();
    assert_eq!(withdrawn.check.offered(), None);
    assert_eq!(withdrawn.attempt, active.attempt);
    start(&hub).await;
    assert_eq!(hub.updates.current(), withdrawn);
    hub.look_for_update(&on(feed, "0.1.8", dir.path()), Duration::ZERO).await;
    let newer = hub.updates.current();
    assert_eq!(newer.check.offered(), Some("0.1.10"));
    assert_eq!(newer.attempt, active.attempt);
    finish.now();

    let failed = told(&hub, failed).await;
    assert_eq!(failed.check, newer.check);
    assert!(failed.through > newer.through);
}
