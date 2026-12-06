use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use fetching::serving::{Reply, serve};
use process::testing::Shipped;
use protocol::client::{ErrorCode, HubNotice};
use protocol::model::{HubUpdate, Observation, Observed, ReleaseOffer, Rev, UpdateAttempt};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::UpdateFeedKey;

use super::UpdateFeed;
use super::looking::Source;
use super::release_archive::{TAKEN_HERE, archive};
use crate::hub::stand_in_workers::TIMEOUT;
use crate::hub::tests::{hub_in, hub_in_again, hub_with_adapter};
use crate::provider_link::tests::adapter_making;
use crate::published_workers::tests::ARM;
use crate::versions::WORKERS;

fn release(version: &str, archive: bool) -> String {
    let speaks = format!(r#"{{"oldest":{},"newest":{}}}"#, WORKERS.newest, WORKERS.newest);
    let hub = format!(r#","Hub":{{"FileName":"{}","Size":9,"SHA1":"A","SHA256":"B"}}"#, archive_name(version));
    let hub = if archive { hub.as_str() } else { "" };
    format!(r#"{{"Version":"{version}","Type":"Full","WorkerVersions":{speaks}{hub}}}"#)
}

/// `signed_by` is the key the hub checks it with, or else the one that signed it.
fn served(releases: &[String], signed_by: Option<UpdateFeedKey>) -> UpdateFeed {
    served_beside(releases, signed_by, Vec::new())
}

/// The feed is on the Mac's older channel, `osx`, which a hub built before the channel was renamed `macos-arm64`
/// reads. The archives it lists are on the newer channel, as `bridge` in `tools/package/publish.py` lists them.
fn served_beside(releases: &[String], signed_by: Option<UpdateFeedKey>, files: Vec<(String, Reply)>) -> UpdateFeed {
    served_signing(releases, signed_by, |_| files)
}

/// With the record of the Linux ARM64 hub of each of `published` beside the feed, as `tools/package/publish.py`
/// writes one, signed as the feed is.
fn served_published(releases: &[String], published: &[&str]) -> UpdateFeed {
    served_signing(releases, None, |pair| {
        let record = |version: &&str| {
            let name = format!("Roundhouse-{version}-linux-arm64-hub");
            let sha256 = "AB".repeat(32);
            let record = format!(
                r#"{{"Version":"{version}","FileName":"{name}.tar.gz","Size":9,"SHA1":"A","SHA256":"{sha256}"}}"#
            );
            let signature = pair.sign(record.as_bytes()).as_ref().to_vec();
            [(format!("{name}.json"), Reply::file(record)), (format!("{name}.json.sig"), Reply::file(signature))]
        };
        published.iter().flat_map(record).collect()
    })
}

/// `files` are served beside the feed, and can be signed with the pair that signs it.
fn served_signing(
    releases: &[String],
    signed_by: Option<UpdateFeedKey>,
    files: impl FnOnce(&Ed25519KeyPair) -> Vec<(String, Reply)>,
) -> UpdateFeed {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let feed = format!(r#"{{"Assets":[{}]}}"#, releases.join(","));
    let signature = pair.sign(feed.as_bytes()).as_ref().to_vec();
    let mut paths = vec![
        ("releases.osx.json".to_owned(), vec![Reply::file(feed)]),
        ("releases.osx.json.sig".to_owned(), vec![Reply::file(signature)]),
    ];
    paths.extend(files(&pair).into_iter().map(|(name, reply)| (name, vec![reply])));
    let server = serve(paths).unwrap();
    let key = UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap());
    UpdateFeed { base: server.base.clone(), key: signed_by.unwrap_or(key), channel: "osx" }
}

async fn listed(hub: &crate::hub::Hub) -> Option<HubUpdate> {
    hub.records_list().await.unwrap().hub_update
}

async fn offered(hub: &crate::hub::Hub) -> Option<Observed<ReleaseOffer>> {
    let listed = hub.records_list().await.unwrap().observations;
    listed.into_iter().find_map(|observation| {
        let Observation::ReleaseOffered { offered, .. } = observation else { return None };
        Some(offered)
    })
}

fn offer(version: Option<&str>) -> ReleaseOffer {
    ReleaseOffer { version: version.map(str::to_string) }
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-hub-looks-for-a-newer-release-itself-and-tells-every-client-what-it-found"
)]
#[tokio::test]
async fn a_hub_tells_its_clients_the_release_it_would_update_to() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut notices = hub.subscribe_feed();
    let feed = served(&[release("0.1.9", true), release("0.1.10", false)], None);

    hub.look_for_update(&on(feed, "0.1.8"), Duration::ZERO).await;

    let told = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(HubNotice::HubUpdate(update)) = notices.recv().await.map(std::sync::Arc::unwrap_or_clone) {
                return update;
            }
        }
    });
    let told = told.await.expect("the feed never told of the update");
    assert_eq!(told.problem, None);
    assert_eq!(listed(&hub).await, Some(told), "a client connecting later");
    let newest = Some(Observed::Current { value: offer(Some("0.1.9")) });
    assert_eq!(offered(&hub).await, newest, "the newest with an archive");
}

/// The adapter has said nothing when the hub first looks, as when a hub starts, so the look is what asks it.
#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-release-offered-is-the-newest-that-every-workspace-of-the-hub-can-move-to"
)]
#[tokio::test]
async fn a_hub_offers_the_newest_release_that_published_a_worker_for_its_adapters_machines() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_adapter(dir.path(), adapter_making("elsewhere", vec![ARM.into()]));
    let releases = [release("0.1.9", true), release("0.1.10", true)];

    hub.look_for_update(&on(served_published(&releases, &["0.1.9"]), "0.1.8"), Duration::ZERO).await;
    let before = offered(&hub).await;
    hub.look_for_update(&on(served_published(&releases, &["0.1.9", "0.1.10"]), "0.1.8"), Duration::ZERO).await;

    let older = Some(Observed::Current { value: offer(Some("0.1.9")) });
    assert_eq!(before, older, "0.1.10 wasn't published for Linux on ARM64");
    assert_eq!(offered(&hub).await, Some(Observed::Current { value: offer(Some("0.1.10")) }), "once it is");
    assert_eq!(listed(&hub).await.unwrap().problem, None);
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-hub-looks-for-a-newer-release-itself-and-tells-every-client-what-it-found"
)]
#[tokio::test]
async fn a_hub_on_the_newest_release_says_none_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let feed = served(&[release("0.1.9", true)], None);

    hub.look_for_update(&on(feed, "0.1.9"), Duration::ZERO).await;

    let update = listed(&hub).await.expect("the hub read the feed");
    assert_eq!(update.problem, None);
    assert_eq!(offered(&hub).await, Some(Observed::Current { value: offer(None) }));
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-hub-looks-for-a-newer-release-itself-and-tells-every-client-what-it-found"
)]
#[tokio::test]
async fn a_feed_signed_with_another_key_changes_nothing_but_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8"), Duration::ZERO).await;
    let before = listed(&hub).await.unwrap();
    let read_at_ms = crate::store::now_ms();
    let another = served(&[release("0.1.9", true)], None).key;

    let planted = served(&[release("0.1.9", true), release("0.1.20", true)], Some(another));
    hub.look_for_update(&on(planted, "0.1.8"), Duration::ZERO).await;

    let after = listed(&hub).await.unwrap();
    assert!(after.problem.as_deref().is_some_and(|problem| problem.contains("signature")), "{after:?}");
    assert!(after.rev > before.rev, "a newer copy, so every client takes it");
    let Some(Observed::AsOf { value, as_of_ms }) = offered(&hub).await else { panic!("not as of the read before") };
    assert_eq!(value, offer(Some("0.1.9")));
    assert!(as_of_ms <= read_at_ms, "as of the read that worked");
}

#[tokio::test]
async fn a_hub_that_hasnt_read_the_feed_lists_no_update() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let never = (listed(&hub).await, offered(&hub).await);
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8"), Duration::ZERO).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    assert_eq!(never, (None, None));
    assert_eq!((listed(&again).await, offered(&again).await), (None, None), "not known after a restart");
}

fn archive_name(version: &str) -> String {
    format!("Roundhouse-{version}-macos-arm64-hub.tar.gz")
}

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

fn on(feed: UpdateFeed, running: &'static str) -> Source {
    Source { feed, running }
}

/// A hub on 0.1.8 that reads a feed with 0.1.9, whose archive is served as `served`, though the feed describes it as
/// `archive`, and that has read it, so it would update to it.
async fn found_update(dir: &std::path::Path, archive: &[u8], served: Reply) -> (Arc<crate::hub::Hub>, Source) {
    let hub = hub_in(dir);
    let feed = served_beside(&[release_of("0.1.9", archive)], None, vec![(archive_name("0.1.9"), served)]);
    hub.updates.read_from(feed.clone(), "0.1.8");
    let source = on(feed, "0.1.8");
    hub.look_for_update(&source, Duration::ZERO).await;
    (hub, source)
}

async fn told(notices: &mut crate::hub::Notices, wanted: impl Fn(&HubUpdate) -> bool) -> HubUpdate {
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

fn failed(update: &HubUpdate) -> bool {
    matches!(&update.attempt, Some(UpdateAttempt::Failed { to, .. }) if to == "0.1.9")
}

fn under_way() -> UpdateAttempt {
    UpdateAttempt::UnderWay { to: "0.1.9".into() }
}

#[spec_link::spec("updates/updating-a-hub.md", "the-hub-downloads-the-release-checks-it-and-restarts-on-it")]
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

/// As the app asks the hub it started, once the app has updated. The request that asks is under way too, and isn't
/// waited for.
#[spec_link::spec(
    "updates/new-version.md",
    "once-the-app-is-on-a-new-version-it-restarts-its-hub-on-that-version-at-once-and-no-agent-stops"
)]
#[tokio::test]
async fn a_restart_a_client_asks_for_waits_for_any_other_request_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.requests.store(2, Ordering::SeqCst);

    hub.request_restart(1);
    let while_one_is = tokio::time::timeout(Duration::from_millis(300), hub.shutdown.notified()).await;
    hub.requests.store(1, Ordering::SeqCst);

    assert!(while_one_is.is_err(), "it went with another request under way");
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
async fn a_hub_that_doesnt_read_the_feed_refuses_to_update() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());

    let refused = hub.update_to("0.1.9".into()).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::InvalidRequest, "{refused:?}");
}

#[spec_link::spec("updates/updating-a-hub.md", "the-hub-downloads-the-release-checks-it-and-restarts-on-it")]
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

#[spec_link::spec("updates/updating-a-hub.md", "the-hub-downloads-the-release-checks-it-and-restarts-on-it")]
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
