//! A service hub downloads, checks and places its selected release before restarting.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use fetching::serving::Reply;
use process::testing::Shipped;
use protocol::client::ErrorCode;
use protocol::client::updates::{HubUpdatesClient, UpdateAttempt, UpdateOutcome, UpdateStatus};
use protocol::model::HubSettingsChange;

use super::looking::{archive_name, on, served_beside};
use crate::hub::tests::hub_in;
use crate::hub::updates::looking::Source;
use crate::hub::updates::release_archive::{TAKEN_HERE, archive};
use crate::versions::WORKERS;

fn release_of(version: &str, archive: &[u8]) -> String {
    let speaks = format!(r#"{{"oldest":{},"newest":{}}}"#, WORKERS.newest, WORKERS.newest);
    let mut sha256 = String::new();
    for byte in ring::digest::digest(&ring::digest::SHA256, archive).as_ref() {
        write!(sha256, "{byte:02X}").unwrap();
    }
    let (name, size) = (archive_name(version), archive.len());
    let hub = format!(r#""Hub":{{"FileName":"{name}","Size":{size},"SHA1":"A","SHA256":"{sha256}"}}"#);
    format!(r#"{{"Version":"{version}","Type":"Full","WorkerVersions":{speaks},{hub}}}"#)
}

/// A hub on 0.1.8 that reads a feed with 0.1.9, whose archive is served as `served`, though the feed describes it as
/// `archive`.
pub(super) fn reading_update(dir: &std::path::Path, archive: &[u8], served: Reply) -> (Arc<crate::hub::Hub>, Source) {
    let hub = hub_in(dir);
    hub.carry_out(&hub.store().hub_settings().unwrap());
    let feed = served_beside(&[release_of("0.1.9", archive)], None, vec![(archive_name("0.1.9"), served)]);
    hub.updates.read_from(feed.clone(), "0.1.8", dir.join("service"));
    (hub, on(feed, "0.1.8", dir))
}

/// As [`reading_update`], having read it, so it would update to it.
pub(super) async fn found_update(
    dir: &std::path::Path,
    archive: &[u8],
    served: Reply,
) -> (Arc<crate::hub::Hub>, Source) {
    let (hub, source) = reading_update(dir, archive, served);
    hub.look_for_update(&source, Duration::ZERO).await;
    (hub, source)
}

pub(super) async fn told(hub: &crate::hub::Hub, wanted: impl Fn(&UpdateStatus) -> bool) -> UpdateStatus {
    let mut changes = hub.updates.changes();
    waiting::task::for_signal("the expected update status", async {
        loop {
            let update = hub.updates.current();
            if wanted(&update) {
                return update;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
}

pub(super) async fn request(hub: &Arc<crate::hub::Hub>) -> UpdateOutcome {
    HubUpdatesClient::new(hub.seven_for_test("cli", tokio::runtime::Handle::current())).update().await.unwrap()
}

pub(super) async fn start(hub: &Arc<crate::hub::Hub>) {
    assert_eq!(request(hub).await, UpdateOutcome::Updating { to: "0.1.9".into() });
}

pub(super) fn failed(update: &UpdateStatus) -> bool {
    matches!(&update.attempt, Some(UpdateAttempt::Failed { to, .. }) if to == "0.1.9")
}

pub(super) fn under_way() -> UpdateAttempt {
    UpdateAttempt::UnderWay { to: "0.1.9".into() }
}

#[cfg(unix)]
#[tokio::test]
async fn a_hub_asked_to_update_places_the_release_and_restarts() {
    for &shipped in TAKEN_HERE {
        let dir = tempfile::tempdir().unwrap();
        let placed = dir.path().join("placed");
        let archive = archive(shipped, "0.1.9", "0.1.9", &placed);
        let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;

        start(&hub).await;

        let updating = hub.updates.current();
        assert_eq!(updating.attempt, Some(under_way()), "{shipped:?}");
        waiting::task::for_signal(format!("{shipped:?}: the hub never went to restart"), hub.shutdown.notified()).await;
        assert!(hub.restarting(), "{shipped:?}: the hub never went to restart");
        assert_eq!(std::fs::read_to_string(&placed).unwrap(), "placed\n", "{shipped:?}: the release placed itself");
        assert!(!dir.path().join("service/.update").exists(), "{shipped:?}: what it downloaded is gone");
    }
}

/// Its own request was answered as it started, so a request under way is another client's.
#[cfg(unix)]
#[tokio::test]
async fn an_update_restarts_only_once_no_request_is_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive(Shipped::Program, "0.1.9", "0.1.9", &dir.path().join("placed"));
    let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;
    hub.requests.store(1, Ordering::SeqCst);

    start(&hub).await;
    waiting::task::wait("the hub never placed the release", || hub.restarting()).await;
    tokio::select! {
        biased;
        () = hub.shutdown.notified() => panic!("it went with a request under way"),
        () = waiting::task::wait("the restart loop never checked requests", || {
            hub.restart_waits.load(Ordering::SeqCst) >= 1
        }) => {}
    }
    hub.requests.store(0, Ordering::SeqCst);

    waiting::task::for_signal("the hub never went to restart", hub.shutdown.notified()).await;
}

#[tokio::test]
async fn a_hub_that_doesnt_read_the_feed_refuses_to_update_or_to_be_set_to_update_itself() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());

    let refused = request(&hub).await;
    let unset = hub.hub_configure(updating_itself(true)).await.unwrap_err();

    assert!(matches!(refused, UpdateOutcome::Unavailable { .. }));
    assert_eq!(unset.code, ErrorCode::Unavailable, "{unset:?}");
    let listed = hub.records_list().await.unwrap().hub_settings.unwrap();
    assert_eq!(listed.auto_update, None, "it says nothing of it");
}

pub(super) fn updating_itself(on: bool) -> HubSettingsChange {
    HubSettingsChange { auto_update: Some(on), ..HubSettingsChange::default() }
}

#[tokio::test]
async fn an_archive_other_than_the_feeds_is_never_placed() {
    let dir = tempfile::tempdir().unwrap();
    let placed = dir.path().join("placed");
    let archive = archive(Shipped::Program, "0.1.9", "0.1.9", &placed);
    let mut tampered = archive.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0xff;
    let (hub, _) = found_update(dir.path(), &archive, Reply::file(tampered)).await;

    start(&hub).await;

    told(&hub, failed).await;
    assert_eq!(hub.updates.current().check.offered(), Some("0.1.9"), "to try again");
    assert!(!placed.exists());
    assert!(!hub.restarting());
    start(&hub).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_release_whose_hub_or_worker_is_another_build_is_never_placed() {
    for &shipped in TAKEN_HERE {
        for (daemon, worker) in [("0.1.10", "0.1.9"), ("0.1.9", "0.1.10")] {
            let dir = tempfile::tempdir().unwrap();
            let placed = dir.path().join("placed");
            let archive = archive(shipped, daemon, worker, &placed);
            let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;

            start(&hub).await;

            told(&hub, failed).await;
            assert!(!placed.exists(), "{shipped:?}");
            assert!(!hub.restarting(), "{shipped:?}");
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn seven_takes_the_latest_offer_and_keeps_the_selected_download_when_the_feed_moves_again() {
    use super::looking::{release, served};

    let dir = tempfile::tempdir().unwrap();
    let placed = dir.path().join("placed");
    let bytes = archive(Shipped::Program, "0.1.9", "0.1.9", &placed);
    let (held, finish) = Reply::file(bytes.clone()).held_after(1);
    let hub = hub_in(dir.path());
    let feed = served_beside(&[release_of("0.1.9", &bytes)], None, vec![(archive_name("0.1.9"), held)]);
    hub.updates.read_from(feed.clone(), "0.1.7", dir.path().join("service"));
    let selected = on(feed, "0.1.7", dir.path());
    let api = HubUpdatesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    assert!(matches!(api.update().await.unwrap(), UpdateOutcome::Unavailable { .. }));

    let check = |version| on(served(&[release(version, true)], None), "0.1.7", dir.path());
    hub.look_for_update(&check("0.1.8"), Duration::ZERO).await;
    assert_eq!(api.current().snapshot().await.unwrap().check.offered(), Some("0.1.8"));
    hub.look_for_update(&on(served(&[], None), "0.1.7", dir.path()), Duration::ZERO).await;
    assert_eq!(api.update().await.unwrap(), UpdateOutcome::Current);
    assert!(hub.updates.current().attempt.is_none());

    hub.look_for_update(&check("0.1.8"), Duration::ZERO).await;
    hub.look_for_update(&selected, Duration::ZERO).await;
    let updating = UpdateOutcome::Updating { to: "0.1.9".into() };
    assert_eq!(api.update().await.unwrap(), updating);
    hub.look_for_update(&check("0.1.10"), Duration::ZERO).await;
    let newer = hub.updates.current();
    assert_eq!(newer.check.offered(), Some("0.1.10"));
    assert_eq!(api.update().await.unwrap(), updating);
    assert_eq!(api.check_and_update().await.unwrap(), updating);
    assert_eq!(hub.updates.current(), newer);

    finish.now();
    waiting::task::for_signal("the hub never went to restart", hub.shutdown.notified()).await;
    assert_eq!(std::fs::read_to_string(placed).unwrap(), "placed\n");
}

#[tokio::test]
async fn after_a_lost_answer_an_explicit_retry_uses_the_new_offer() {
    use super::looking::{release, served};

    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = found_update(dir.path(), b"expected", Reply::file("tampered")).await;
    let api = HubUpdatesClient::new(hub.seven_for_test("cli", tokio::runtime::Handle::current()));

    drop(api.update().enqueue().unwrap());
    told(&hub, failed).await;
    let newer = on(served(&[release("0.1.10", true)], None), "0.1.8", dir.path());
    hub.look_for_update(&newer, Duration::ZERO).await;

    assert!(matches!(hub.updates.current().attempt, Some(UpdateAttempt::Failed { to, .. }) if to == "0.1.9"));
    assert_eq!(api.update().await.unwrap(), UpdateOutcome::Updating { to: "0.1.10".into() });
    told(&hub, |update| matches!(&update.attempt, Some(UpdateAttempt::Failed { to, .. }) if to == "0.1.10")).await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_service_installs_the_versioned_hub_named_by_the_new_feed() {
    use fetching::serving::{NOWHERE, serve};
    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    let dir = tempfile::tempdir().unwrap();
    let placed = dir.path().join("placed");
    let bytes = archive(Shipped::Program, "0.1.9", "0.1.9", &placed);
    let body = format!(r#"{{"Assets":[{}]}}"#, release_of("0.1.9", &bytes));
    let pair = Ed25519KeyPair::from_seed_unchecked(&[4; 32]).unwrap();
    let signature = pair.sign(body.as_bytes()).as_ref().to_vec();
    let key = update_feed::UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap());
    let server = serve(vec![
        ("channels/current/macos-arm64.json".into(), vec![Reply::file(body)]),
        ("channels/current/macos-arm64.json.sig".into(), vec![Reply::file(signature)]),
        ("builds/0.1.9/macos-arm64/hub.tar.gz".into(), vec![Reply::file(bytes)]),
    ])
    .unwrap();
    let sources = update_feed::Sources { legacy: NOWHERE.into(), current: Some(server.base.clone()) };
    let feed = crate::UpdateFeed { sources, key, channel: "macos-arm64" };
    let hub = hub_in(dir.path());
    hub.carry_out(&hub.store().hub_settings().unwrap());
    hub.updates.read_from(feed.clone(), "0.1.8", dir.path().join("service"));
    hub.look_for_update(&on(feed, "0.1.8", dir.path()), Duration::ZERO).await;
    start(&hub).await;
    waiting::task::for_signal("the hub to restart after installing the versioned archive", hub.shutdown.notified())
        .await;
    assert!(hub.restarting());
    assert_eq!(std::fs::read_to_string(placed).unwrap(), "placed\n");
}
