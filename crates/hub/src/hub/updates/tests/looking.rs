//! What a hub that reads the update feed finds in it, and tells its clients.

use std::sync::Arc;
use std::time::Duration;

use fetching::serving::{Reply, serve};
use protocol::client::updates::{Check, HubUpdatesClient, Reading, UpdateOutcome};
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
            let record = serde_json::json!({
                "Version": version, "FileName": format!("{name}.tar.gz"), "Size": 9, "SHA256": sha256,
                "Worker": {"FileName": format!("Roundhouse-{version}-linux-arm64-worker.tar.gz"), "Size": 6, "SHA256": sha256}
            }).to_string();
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
    UpdateFeed { sources: update_feed::Sources::flat(&server.base), key: signed_by.unwrap_or(key), channel: "osx" }
}

#[tokio::test]
async fn a_hub_tells_its_clients_the_release_it_would_update_to() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = HubUpdatesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = api.current().watch().await.unwrap();
    let feed = served(&[release("0.1.9", true), release("0.1.10", false)], None);

    hub.look_for_update(&on(feed, "0.1.8", dir.path()), Duration::ZERO).await;

    let rrpc::Update::Value(told) = tokio::time::timeout(TIMEOUT, watch.next()).await.unwrap().unwrap() else {
        panic!()
    };
    assert_eq!(api.current().snapshot().await.unwrap(), told, "a client connecting later");
    assert_eq!(told.check.offered(), Some("0.1.9"), "the newest with an archive");
}

/// The provider has said nothing when the hub first looks, as when a hub starts, so the look is what asks it.
#[tokio::test]
async fn a_hub_offers_the_newest_release_that_published_a_worker_for_its_providers_machines() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(hub_with_provider(dir.path(), provider_making("elsewhere", vec![ARM.into()])));
    let releases = [release("0.1.9", true), release("0.1.10", true)];

    let published = served_published(&releases, &["0.1.9", "0.1.10"]);
    hub.updates.read_from(published, "0.1.8", dir.path().join("service"));
    let api = HubUpdatesClient::new(hub.seven_for_test("cli", tokio::runtime::Handle::current()));
    let earlier = on(served_published(&releases, &["0.1.9"]), "0.1.8", dir.path());
    hub.look_for_update(&earlier, Duration::ZERO).await;
    assert_eq!(hub.updates.current().check.offered(), Some("0.1.9"), "0.1.10 lacks a Linux ARM64 worker");
    let missing = on(served_published(&releases, &[]), "0.1.8", dir.path());
    hub.look_for_update(&missing, Duration::ZERO).await;
    assert_eq!(hub.updates.current().check.offered(), None);

    let update = api.check_and_update().await.unwrap();

    assert_eq!(update, UpdateOutcome::Updating { to: "0.1.10".into() });
    assert_eq!(hub.updates.current().check.offered(), Some("0.1.10"), "once it is");
}

#[tokio::test]
async fn a_hub_on_the_newest_release_says_none_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let feed = served(&[release("0.1.9", true)], None);

    hub.updates.read_from(feed, "0.1.9", dir.path().join("service"));
    let api = HubUpdatesClient::new(hub.seven_for_test("cli", tokio::runtime::Handle::current()));

    let outcome = api.check_and_update().await.unwrap();

    assert_eq!(outcome, UpdateOutcome::Current);
    assert!(matches!(hub.updates.current().check, Check::Checked(Reading { version: None, .. })));
}

#[tokio::test]
async fn a_failed_manual_check_doesnt_start_the_last_offer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.updates.read_from(UpdateFeed::unserved(), "0.1.8", dir.path().join("service"));
    let previous = on(served(&[release("0.1.9", true)], None), "0.1.8", dir.path());
    hub.look_for_update(&previous, Duration::ZERO).await;
    let api = HubUpdatesClient::new(hub.seven_for_test("cli", tokio::runtime::Handle::current()));

    let outcome = api.check_and_update().await.unwrap();

    let status = hub.updates.current();
    assert_eq!(status.check.offered(), Some("0.1.9"));
    let Check::Failed { reason, .. } = status.check else { panic!() };
    assert_eq!(outcome, UpdateOutcome::Unavailable { reason });
    assert!(status.attempt.is_none());
}

#[tokio::test]
async fn a_feed_signed_with_another_key_changes_nothing_but_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8", dir.path()), Duration::ZERO).await;
    let before = hub.updates.current();
    let read_at_ms = crate::store::now_ms();
    let another = served(&[release("0.1.9", true)], None).key;

    let planted = served(&[release("0.1.9", true), release("0.1.20", true)], Some(another));
    hub.look_for_update(&on(planted, "0.1.8", dir.path()), Duration::ZERO).await;

    let after = hub.updates.current();
    assert!(after.through > before.through);
    let Check::Failed { reason, previous: Some(previous), .. } = after.check else { panic!() };
    assert!(reason.contains("signature"), "{reason}");
    assert_eq!(previous.version.as_deref(), Some("0.1.9"));
    assert!(previous.at_ms <= read_at_ms);
    assert_eq!(Check::Checked(previous), before.check);
}

#[tokio::test]
async fn a_hub_that_hasnt_read_the_feed_lists_no_update() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let never = hub.updates.current();
    hub.look_for_update(&on(served(&[release("0.1.9", true)], None), "0.1.8", dir.path()), Duration::ZERO).await;
    drop(hub);

    let again = hub_in_again(dir.path());

    assert_eq!(never.check, Check::NotManaged);
    assert_eq!(again.updates.current(), never, "not known after a restart");
}

pub(super) fn archive_name(version: &str) -> String {
    format!("Roundhouse-{version}-macos-arm64-hub.tar.gz")
}

pub(super) fn on(feed: UpdateFeed, running: &'static str, dir: &std::path::Path) -> Source {
    Source { feed, running, service_builds: dir.join("service") }
}
