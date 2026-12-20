//! What a hub that reads the update feed finds in it, and tells its clients.

use std::time::Duration;

use fetching::serving::{Reply, serve};
use protocol::client::HubNotice;
use protocol::model::{HubUpdate, Observation, Observed, ReleaseOffer};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::UpdateFeedKey;

use crate::hub::stand_in_workers::TIMEOUT;
use crate::hub::tests::{hub_in, hub_in_again, hub_with_provider};
use crate::hub::updates::UpdateFeed;
use crate::hub::updates::looking::Source;
use crate::provider_link::tests::provider_making;
use crate::published_workers::tests::ARM;
use crate::versions::WORKERS;

pub(super) fn release(version: &str, archive: bool) -> String {
    let speaks = format!(r#"{{"oldest":{},"newest":{}}}"#, WORKERS.newest, WORKERS.newest);
    let hub = format!(r#","Hub":{{"FileName":"{}","Size":9,"SHA1":"A","SHA256":"B"}}"#, archive_name(version));
    let hub = if archive { hub.as_str() } else { "" };
    format!(r#"{{"Version":"{version}","Type":"Full","WorkerVersions":{speaks}{hub}}}"#)
}

/// `signed_by` is the key the hub checks it with, or else the one that signed it.
pub(super) fn served(releases: &[String], signed_by: Option<UpdateFeedKey>) -> UpdateFeed {
    served_beside(releases, signed_by, Vec::new())
}

/// The feed is on the Mac's older channel, `osx`, which a hub built before the channel was renamed `macos-arm64`
/// reads. The archives it lists are on the newer channel, as `bridge` in `tools/publish` lists them.
pub(super) fn served_beside(
    releases: &[String],
    signed_by: Option<UpdateFeedKey>,
    files: Vec<(String, Reply)>,
) -> UpdateFeed {
    served_signing(releases, signed_by, |_| files)
}

/// With the record of the Linux ARM64 hub of each of `published` beside the feed, as `tools/publish`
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

pub(super) async fn listed(hub: &crate::hub::Hub) -> Option<HubUpdate> {
    hub.records_list().await.unwrap().hub_update
}

pub(super) async fn offered(hub: &crate::hub::Hub) -> Option<Observed<ReleaseOffer>> {
    let listed = hub.records_list().await.unwrap().observations;
    listed.into_iter().find_map(|observation| {
        let Observation::ReleaseOffered { offered, .. } = observation else { return None };
        Some(offered)
    })
}

pub(super) fn offer(version: Option<&str>) -> ReleaseOffer {
    ReleaseOffer { version: version.map(str::to_string) }
}

#[tokio::test]
async fn a_hub_tells_its_clients_the_release_it_would_update_to() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut notices = hub.subscribe_feed();
    let feed = served(&[release("0.1.9", true), release("0.1.10", false)], None);

    hub.look_for_update(&on(feed, "0.1.8", dir.path()), Duration::ZERO).await;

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

/// The provider has said nothing when the hub first looks, as when a hub starts, so the look is what asks it.
#[tokio::test]
async fn a_hub_offers_the_newest_release_that_published_a_worker_for_its_providers_machines() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_provider(dir.path(), provider_making("elsewhere", vec![ARM.into()]));
    let releases = [release("0.1.9", true), release("0.1.10", true)];

    hub.look_for_update(&on(served_published(&releases, &["0.1.9"]), "0.1.8", dir.path()), Duration::ZERO).await;
    let before = offered(&hub).await;
    hub.look_for_update(&on(served_published(&releases, &["0.1.9", "0.1.10"]), "0.1.8", dir.path()), Duration::ZERO)
        .await;

    let older = Some(Observed::Current { value: offer(Some("0.1.9")) });
    assert_eq!(before, older, "0.1.10 wasn't published for Linux on ARM64");
    assert_eq!(offered(&hub).await, Some(Observed::Current { value: offer(Some("0.1.10")) }), "once it is");
    assert_eq!(listed(&hub).await.unwrap().problem, None);
}

#[tokio::test]
async fn a_hub_on_the_newest_release_says_none_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let feed = served(&[release("0.1.9", true)], None);

    hub.look_for_update(&on(feed, "0.1.9", dir.path()), Duration::ZERO).await;

    let update = listed(&hub).await.expect("the hub read the feed");
    assert_eq!(update.problem, None);
    assert_eq!(offered(&hub).await, Some(Observed::Current { value: offer(None) }));
}

#[tokio::test]
async fn a_feed_signed_with_another_key_changes_nothing_but_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8", dir.path()), Duration::ZERO).await;
    let before = listed(&hub).await.unwrap();
    let read_at_ms = crate::store::now_ms();
    let another = served(&[release("0.1.9", true)], None).key;

    let planted = served(&[release("0.1.9", true), release("0.1.20", true)], Some(another));
    hub.look_for_update(&on(planted, "0.1.8", dir.path()), Duration::ZERO).await;

    let after = listed(&hub).await.unwrap();
    assert!(after.problem.as_deref().is_some_and(|problem| problem.contains("signature")), "{after:?}");
    assert!(after.rev > before.rev, "a newer copy, so every client takes it");
    let Some(Observed::AsOf { value, as_of_ms }) = offered(&hub).await else { panic!("not as of the read before") };
    assert_eq!(value, offer(Some("0.1.9")));
    assert!(as_of_ms <= read_at_ms, "as of the read that worked");
    let status = hub.updates.current();
    let protocol::client::updates::Check::Failed { at_ms, reason, previous: Some(previous) } = status.check else {
        panic!("expected the failed check with a dated offer")
    };
    assert_eq!(status.through, after.rev);
    assert_eq!((at_ms, Some(reason)), (after.looked_at_ms, after.problem));
    assert_eq!(previous.at_ms, as_of_ms);
    assert_eq!(previous.version, value.version);
}

#[tokio::test]
async fn a_hub_that_hasnt_read_the_feed_lists_no_update() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let never = (listed(&hub).await, offered(&hub).await);
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8", dir.path()), Duration::ZERO).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    assert_eq!(never, (None, None));
    assert_eq!((listed(&again).await, offered(&again).await), (None, None), "not known after a restart");
}

pub(super) fn archive_name(version: &str) -> String {
    format!("Roundhouse-{version}-macos-arm64-hub.tar.gz")
}

pub(super) fn on(feed: UpdateFeed, running: &'static str, dir: &std::path::Path) -> Source {
    Source { feed, running, service_builds: dir.join("service") }
}
