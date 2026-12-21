use fetching::serving::{NOWHERE, Reply, Server, serve};
use protocol::model::WorkerTarget;
use providers::{PublishedWorker, WorkerBinary};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::UpdateFeedKey;

use super::reading::{NoPublishedWorker, PublishedWorkers, ReleasedHubs};

pub(crate) const VERSION: &str = "0.1.7";
pub(crate) const ARM: &str = "aarch64-unknown-linux-gnu";
pub(crate) const AMD: &str = "x86_64-unknown-linux-gnu";
const MAC: &str = "aarch64-apple-darwin";
const RECORD: &str = "Roundhouse-0.1.7-linux-arm64-hub.json";
pub(crate) const ARCHIVE: &str = "Roundhouse-0.1.7-linux-arm64-worker.tar.gz";
const SHA256: &str = "89ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF01234567";

/// A release that published its hub for Linux on ARM64, and for no other machine: the record beside the archive, as
/// `tools/publish` writes one, and each of `signatures` in turn, or its key's signature.
fn release(signatures: Option<Vec<Vec<u8>>>) -> (Server, ReleasedHubs) {
    signed_release(Some(ARCHIVE), signatures)
}

fn signed_release(worker: Option<&str>, signatures: Option<Vec<Vec<u8>>>) -> (Server, ReleasedHubs) {
    serve_record(RECORD, worker, signatures)
}

fn serve_record(path: &str, worker: Option<&str>, signatures: Option<Vec<Vec<u8>>>) -> (Server, ReleasedHubs) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let mut record = serde_json::json!({
        "Version": VERSION, "FileName": "Roundhouse-0.1.7-linux-arm64-hub.tar.gz", "Size": 900, "SHA256": "CD".repeat(32),
    });
    if let Some(name) = worker {
        record["Worker"] = serde_json::json!({"FileName": name, "Size": 512, "SHA256": SHA256});
    }
    let record = record.to_string();
    let signatures = signatures.unwrap_or_else(|| vec![pair.sign(record.as_bytes()).as_ref().to_vec()]);
    let server = serve(vec![
        (path.to_owned(), vec![Reply::file(record)]),
        (format!("{path}.sig"), signatures.into_iter().map(Reply::file).collect()),
    ])
    .unwrap();
    let key = UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap());
    let released = ReleasedHubs { sources: update_feed::Sources::flat(&server.base), key };
    (server, released)
}

/// What the hub of that release reads of it.
pub(crate) fn published_for_linux_on_arm64() -> (Server, PublishedWorkers) {
    let (server, released) = release(None);
    (server, PublishedWorkers::of_release(released, VERSION))
}

#[tokio::test]
async fn a_release_s_hub_reads_once_what_was_published_for_each_target_it_holds_no_file_for() {
    let (server, published) = published_for_linux_on_arm64();
    let targets = [ARM.into(), AMD.into(), MAC.into()];
    let file = WorkerBinary { target: AMD.into(), path: "/workers/amd64".into(), sha256: "ab12".into() };

    let first = published.for_targets(&targets, std::slice::from_ref(&file)).await.unwrap();
    let again = published.for_targets(&targets, &[file]).await.unwrap();

    let worker = PublishedWorker {
        target: ARM.into(),
        url: format!("{}/{ARCHIVE}", server.base),
        sha256: SHA256.parse().unwrap(),
    };
    assert_eq!(first, std::slice::from_ref(&worker));
    assert_eq!(again, [worker]);
    assert_eq!(server.asked(), [RECORD.to_owned(), format!("{RECORD}.sig")], "nothing for a file's target or a Mac's");
}

#[tokio::test]
async fn nothing_is_read_for_a_build_that_isnt_a_release_or_a_provider_with_no_linux_machines() {
    let nowhere = ReleasedHubs { sources: update_feed::Sources::flat(NOWHERE), key: UpdateFeedKey([0; 32]) };
    let release = PublishedWorkers::of_release(nowhere, VERSION);

    assert!(PublishedWorkers::none().for_targets(&[ARM.into()], &[]).await.unwrap().is_empty());
    assert!(release.for_targets(&[], &[]).await.unwrap().is_empty(), "as the local provider, which names none");
    assert!(release.for_targets(&[MAC.into()], &[]).await.unwrap().is_empty());

    let unread = release.for_targets(&[ARM.into()], &[]).await;
    assert!(matches!(unread, Err(NoPublishedWorker::Unread { .. })), "{unread:?}");
}

#[tokio::test]
async fn a_record_that_isnt_there_or_isnt_signed_fails_the_read_and_is_read_again_the_next_time() {
    let (server, released) = release(Some(vec![vec![0; 64]]));
    let unsigned = PublishedWorkers::of_release(released, VERSION);

    let missing = unsigned.for_targets(&[AMD.into()], &[]).await;
    let refused = unsigned.for_targets(&[ARM.into()], &[]).await;
    let again = unsigned.for_targets(&[ARM.into()], &[]).await;

    assert!(matches!(missing, Err(NoPublishedWorker::NotPublished { .. })), "{missing:?}");
    assert!(matches!(refused, Err(NoPublishedWorker::Refused { .. })), "{refused:?}");
    assert!(matches!(again, Err(NoPublishedWorker::Refused { .. })), "{again:?}");
    assert_eq!(server.asked().iter().filter(|asked| *asked == RECORD).count(), 2, "not kept as read");
}

#[test]
fn a_release_lacks_the_first_machine_it_published_no_worker_for_of_those_that_fetch_one() {
    let (_server, released) = release(None);
    let (arm, amd): (WorkerTarget, WorkerTarget) = (ARM.into(), AMD.into());
    let file = WorkerBinary { target: AMD.into(), path: "/workers/amd64".into(), sha256: "ab12".into() };

    assert_eq!(released.lacking(VERSION, &[MAC.into(), arm.clone()], &[]).unwrap(), None);
    assert_eq!(released.lacking(VERSION, &[arm.clone(), amd.clone()], &[]).unwrap(), Some(amd.clone()));
    assert_eq!(released.lacking(VERSION, &[arm.clone(), amd], &[file]).unwrap(), None, "a file's target fetches none");
    assert_eq!(released.lacking("0.1.8", std::slice::from_ref(&arm), &[]).unwrap(), Some(arm), "another release");
}

#[test]
fn a_record_that_cant_be_read_or_trusted_isnt_taken_for_a_release_that_lacks_a_worker() {
    let (_server, unsigned) = release(Some(vec![vec![0; 64]]));
    let nowhere = ReleasedHubs { sources: update_feed::Sources::flat(NOWHERE), key: UpdateFeedKey([0; 32]) };

    let refused = unsigned.lacking(VERSION, &[ARM.into()], &[]);
    let unread = nowhere.lacking(VERSION, &[ARM.into()], &[]);

    assert!(matches!(refused, Err(NoPublishedWorker::Refused { .. })), "{refused:?}");
    assert!(matches!(unread, Err(NoPublishedWorker::Unread { .. })), "{unread:?}");
}

#[test]
fn a_signed_hub_record_must_list_the_worker_for_the_same_release_and_target() {
    let target = WorkerTarget::from(ARM);
    let lacking = |name| {
        let (_server, released) = signed_release(name, None);
        released.lacking(VERSION, std::slice::from_ref(&target), &[])
    };

    assert_eq!(lacking(None).unwrap(), Some(target.clone()));
    for wrong in ["Roundhouse-0.1.8-linux-arm64-worker.tar.gz", "Roundhouse-0.1.7-linux-amd64-worker.tar.gz"] {
        assert!(matches!(
            lacking(Some(wrong)),
            Err(NoPublishedWorker::Refused { why: update_feed::BadRecord::AnotherArchive(_), .. })
        ));
    }
}

const NESTED: &str = "builds/0.1.7/linux-arm64/hub.json";

#[tokio::test]
async fn the_exact_worker_comes_from_the_same_build_as_its_signed_record() {
    let (current, mut released) = serve_record(NESTED, Some(ARCHIVE), None);
    let legacy = serve(vec![]).unwrap();
    released.sources = update_feed::Sources { current: Some(current.base.clone()), legacy: legacy.base.clone() };
    let published = PublishedWorkers::of_release(released, VERSION);
    let workers = published.for_targets(&[ARM.into()], &[]).await.unwrap();
    let worker = PublishedWorker {
        target: ARM.into(),
        url: format!("{}/builds/0.1.7/linux-arm64/worker.tar.gz", current.base),
        sha256: SHA256.parse().unwrap(),
    };
    assert_eq!(workers, [worker]);
    assert_eq!(current.asked(), [NESTED.to_owned(), format!("{NESTED}.sig")]);
    assert!(legacy.asked().is_empty());
}

#[tokio::test]
async fn an_old_build_can_still_fetch_its_exact_worker_but_a_missing_signature_stops_the_lookup() {
    let (legacy, mut released) = release(None);
    let current = serve(vec![(NESTED.into(), vec![Reply::page_with("404 Not Found", ""), Reply::file("{}")])]).unwrap();
    released.sources.current = Some(current.base.clone());
    let published = PublishedWorkers::of_release(released.clone(), VERSION);
    let workers = published.for_targets(&[ARM.into()], &[]).await.unwrap();
    assert_eq!(workers[0].url, format!("{}/{ARCHIVE}", legacy.base));

    let published = PublishedWorkers::of_release(released, VERSION);
    let refused = published.for_targets(&[ARM.into()], &[]).await;
    assert!(matches!(refused, Err(NoPublishedWorker::Unread { .. })), "{refused:?}");
    assert_eq!(legacy.asked(), [RECORD.to_owned(), format!("{RECORD}.sig")]);
}
