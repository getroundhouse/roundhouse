//! A hub updating to a release a client asks it to, which it downloads, checks against the feed, places and restarts
//! into.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use fetching::serving::Reply;
use process::testing::Shipped;
use protocol::client::{ErrorCode, HubNotice};
use protocol::model::{HubSettingsChange, HubUpdate, Observed, Rev, UpdateAttempt};

use super::looking::{archive_name, listed, offer, offered, on, served_beside};
use crate::hub::stand_in_workers::TIMEOUT;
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

pub(super) async fn told(notices: &mut crate::hub::Notices, wanted: impl Fn(&HubUpdate) -> bool) -> HubUpdate {
    let told = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(HubNotice::HubUpdate(update)) = notices.recv().await.map(std::sync::Arc::unwrap_or_clone)
                && wanted(&update)
            {
                return update;
            }
        }
    });
    told.await.expect("the hub never told of it")
}

pub(super) fn failed(update: &HubUpdate) -> bool {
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
        let archive = archive(shipped, "0.1.9", &placed);
        let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;
        let mut notices = hub.subscribe_feed();

        hub.update_to("0.1.9".into()).await.unwrap();

        let updating = told(&mut notices, |_| true).await;
        assert_eq!(updating.attempt, Some(under_way()), "{shipped:?}");
        let restarting = tokio::time::timeout(TIMEOUT, hub.shutdown.notified()).await;
        assert!(restarting.is_ok() && hub.restarting(), "{shipped:?}: the hub never went to restart");
        assert_eq!(std::fs::read_to_string(&placed).unwrap(), "placed\n", "{shipped:?}: the release placed itself");
        assert!(!dir.path().join("service/.update").exists(), "{shipped:?}: what it downloaded is gone");
    }
}

/// Its own request was answered as it started, so a request under way is another client's.
#[cfg(unix)]
#[tokio::test]
async fn an_update_restarts_only_once_no_request_is_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive(Shipped::Program, "0.1.9", &dir.path().join("placed"));
    let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;
    hub.requests.store(1, Ordering::SeqCst);

    hub.update_to("0.1.9".into()).await.unwrap();
    waiting::task::until(TIMEOUT, "the hub never placed the release", || hub.restarting()).await;
    let while_one_is = tokio::time::timeout(Duration::from_millis(300), hub.shutdown.notified()).await;
    hub.requests.store(0, Ordering::SeqCst);

    assert!(while_one_is.is_err(), "it went with a request under way");
    tokio::time::timeout(TIMEOUT, hub.shutdown.notified()).await.expect("the hub never went to restart");
}

/// A request sent again after its reply was lost changes nothing, and a read of the feed meanwhile leaves the update
/// as it is.
#[tokio::test]
async fn a_hub_updates_once_at_a_time_to_what_it_found_whatever_it_reads_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive(Shipped::Program, "0.1.9", &dir.path().join("placed"));
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, source) = found_update(dir.path(), &archive, held).await;

    let other = hub.update_to("0.1.10".into()).await.unwrap_err();
    hub.update_to("0.1.9".into()).await.unwrap();
    hub.look_for_update(&source, Duration::ZERO).await;
    let meanwhile = listed(&hub).await.unwrap();
    let again = hub.update_to("0.1.9".into()).await;
    release.now();

    assert_eq!(other.code, ErrorCode::Conflict, "{other:?}");
    assert_eq!(meanwhile.attempt, Some(under_way()), "a read leaves the update as it is");
    assert!(meanwhile.rev > Rev::default());
    again.expect("sent again, it changes nothing");
}

#[tokio::test]
async fn a_hub_that_doesnt_read_the_feed_refuses_to_update_or_to_be_set_to_update_itself() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());

    let refused = hub.update_to("0.1.9".into()).await.unwrap_err();
    let unset = hub.hub_configure(updating_itself(true)).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::InvalidRequest, "{refused:?}");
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
    let archive = archive(Shipped::Program, "0.1.9", &placed);
    let mut tampered = archive.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0xff;
    let (hub, _) = found_update(dir.path(), &archive, Reply::file(tampered)).await;
    let mut notices = hub.subscribe_feed();

    hub.update_to("0.1.9".into()).await.unwrap();

    told(&mut notices, failed).await;
    let still = offered(&hub).await;
    let offered_still = matches!(&still, Some(Observed::Current { value } | Observed::AsOf { value, .. }) if *value == offer(Some("0.1.9")));
    assert!(offered_still, "to try again");
    assert!(!placed.exists());
    assert!(!hub.restarting());
    hub.update_to("0.1.9".into()).await.expect("tried again");
}

#[cfg(unix)]
#[tokio::test]
async fn a_release_whose_daemon_is_another_build_is_never_placed() {
    for &shipped in TAKEN_HERE {
        let dir = tempfile::tempdir().unwrap();
        let placed = dir.path().join("placed");
        let archive = archive(shipped, "0.1.10", &placed);
        let (hub, _) = found_update(dir.path(), &archive, Reply::file(archive.clone())).await;
        let mut notices = hub.subscribe_feed();

        hub.update_to("0.1.9".into()).await.unwrap();

        told(&mut notices, failed).await;
        assert!(!placed.exists(), "{shipped:?}");
        assert!(!hub.restarting(), "{shipped:?}");
    }
}
