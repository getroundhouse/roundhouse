use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::updates::Check;
use protocol::model::UpdateAttempt;

use super::looking::{offer, on, served};
use crate::hub::tests::hub_in;
use crate::hub::updates::looking::Starting;

#[tokio::test]
async fn changing_or_withdrawing_the_offer_preserves_the_admitted_update_and_its_failure() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let feed = served(&[super::looking::release("0.1.9", true)], None);
    hub.updates.read_from(feed.clone(), "0.1.8", dir.path().to_owned());
    let source = on(feed, "0.1.8", dir.path());
    assert_eq!(hub.updates.current().check, Check::NotChecked);
    hub.look_for_update(&source, Duration::ZERO).await;
    let offered = hub.updates.current();
    let mut changes = hub.updates.changes();
    let wrong = hub.update_to("0.1.10".into()).await.unwrap_err();
    assert_eq!(wrong.code, ErrorCode::Conflict);
    assert_eq!(hub.updates.current(), offered);
    assert!(!changes.has_changed().unwrap());

    // Stop at admission, before any archive is downloaded.
    let release = offer(Some("0.1.9"));
    let started = hub.change_update(|f| f.start_updating("0.1.9", Some(&release))).await.unwrap();
    assert!(matches!(started, Starting::Starts { version, .. } if version == "0.1.9"));
    assert!(changes.has_changed().unwrap());
    changes.borrow_and_update();
    let active = hub.updates.current();
    assert!(active.through > offered.through);
    assert_eq!(active.attempt, Some(UpdateAttempt::UnderWay { to: "0.1.9".into() }));
    hub.update_to("0.1.9".into()).await.unwrap();
    assert_eq!(hub.updates.current(), active);
    assert!(!changes.has_changed().unwrap());

    let feed = served(&[super::looking::release("0.1.10", true)], None);
    hub.look_for_update(&on(feed.clone(), "0.1.10", dir.path()), Duration::ZERO).await;
    let withdrawn = hub.updates.current();
    assert_eq!(withdrawn.check.offered(), None);
    assert_eq!(withdrawn.attempt, active.attempt);
    hub.look_for_update(&on(feed, "0.1.8", dir.path()), Duration::ZERO).await;
    let newer = hub.updates.current();
    assert_eq!(newer.check.offered(), Some("0.1.10"));
    assert_eq!(newer.attempt, active.attempt);
    assert_eq!(hub.update_to("0.1.10".into()).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(hub.updates.current(), newer);

    hub.change_update(|f| {
        f.failed("offline".into());
        Ok(())
    })
    .await
    .unwrap();
    let failed = hub.updates.current();
    assert_eq!(failed.check, newer.check);
    assert_eq!(failed.attempt, Some(UpdateAttempt::Failed { to: "0.1.9".into(), why: "offline".into() }));
    assert!(failed.through > newer.through);
}
