use tokio::sync::mpsc;

use super::*;

/// Long enough for a look at a server on this Mac.
pub(super) const LOOK_TIMEOUT: Duration = waiting::LIMIT;

/// What `vpk` puts in an app it packages, as this test's app at 0.1.5.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package><metadata><id>Roundhouse</id><version>0.1.5</version><channel>macos-arm64</channel><mainExe>roundhouse-desktop</mainExe></metadata></package>"#;

pub(super) fn installed() -> (tempfile::TempDir, VelopackLocatorConfig) {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Roundhouse.app");
    let binaries = bundle.join("Contents/MacOS");
    std::fs::create_dir_all(&binaries).unwrap();
    std::fs::write(binaries.join("UpdateMac"), "").unwrap();
    std::fs::write(binaries.join("sq.version"), MANIFEST).unwrap();
    let config = VelopackLocatorConfig {
        RootAppDir: bundle,
        UpdateExePath: binaries.join("UpdateMac"),
        PackagesDir: dir.path().join("packages"),
        ManifestPath: binaries.join("sq.version"),
        CurrentBinaryDir: binaries,
        IsPortable: true,
    };
    (dir, config)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02X}").unwrap();
        text
    })
}

pub(super) const CHANNEL: &str = "channels/stable/macos-arm64.json";

pub(super) fn package_path(version: &str) -> String {
    format!("builds/{version}/macos-arm64/full.nupkg")
}

pub(super) fn package_name(version: &str) -> String {
    format!("Roundhouse-{version}-macos-arm64-full.nupkg")
}

pub(super) fn publish(releases: &[(&str, &[u8], Reply)], signer: &Ed25519KeyPair) -> Server {
    let speaking: Vec<_> =
        releases.iter().map(|(version, package, reply)| (*version, *package, reply.clone(), None)).collect();
    publish_speaking(&speaking, signer)
}

pub(super) fn publish_speaking(releases: &[(&str, &[u8], Reply, Option<Versions>)], signer: &Ed25519KeyPair) -> Server {
    let assets: Vec<_> =
        releases.iter().map(|(version, package, _, speaks)| asset(version, package, *speaks)).collect();
    let (feed, signature) = channel(signer, &assets);
    let mut paths =
        vec![(CHANNEL.to_owned(), vec![Reply::file(feed)]), (format!("{CHANNEL}.sig"), vec![Reply::file(signature)])];
    paths.extend(releases.iter().map(|(version, _, reply, _)| (package_path(version), vec![reply.clone()])));
    serve(paths).unwrap()
}

pub(super) fn asset(version: &str, package: &[u8], speaks: Option<Versions>) -> serde_json::Value {
    let mut asset = serde_json::json!({
        "PackageId": "Roundhouse",
        "Version": version,
        "Type": "Full",
        "FileName": package_name(version),
        "SHA1": hex(digest(&SHA1_FOR_LEGACY_USE_ONLY, package).as_ref()),
        "SHA256": hex(digest(&SHA256, package).as_ref()),
        "Size": package.len(),
    });
    if let Some(speaks) = speaks {
        asset["WorkerVersions"] = serde_json::to_value(speaks).unwrap();
    }
    asset
}

pub(super) fn channel(signer: &Ed25519KeyPair, assets: &[serde_json::Value]) -> (Vec<u8>, Vec<u8>) {
    let version = &assets.last().unwrap()["Version"];
    let feed = serde_json::to_vec(&serde_json::json!({
        "target": "macos-arm64", "version": version, "Assets": assets,
    }))
    .unwrap();
    let signature = signer.sign(&feed).as_ref().to_vec();
    (feed, signature)
}

fn manager(base: &str, key: UpdateFeedKey, installed: &VelopackLocatorConfig) -> UpdateManager {
    manager_keeping(base, key, installed, &ToKeep::oldest_at(None), mpsc::channel(1).0)
}

fn manager_keeping(
    base: &str,
    key: UpdateFeedKey,
    installed: &VelopackLocatorConfig,
    workers: &ToKeep,
    reports: mpsc::Sender<Report>,
) -> UpdateManager {
    let source = SignedSource::waiting(
        update_feed::Sources::new(base),
        Channel::Stable,
        key,
        workers.clone(),
        Duration::ZERO,
        reports,
    );
    UpdateManager::new(source, Some(options()), Some(installed.clone())).unwrap()
}

fn newest(manager: &UpdateManager) -> Result<Option<Box<velopack::UpdateInfo>>, Problem> {
    test_hub::block_on(worker::Checks::default().newest(manager.clone())).map(|found| found.map(|package| package.info))
}

fn downloaded(installed: &VelopackLocatorConfig) -> Vec<String> {
    let found = std::fs::read_dir(&installed.PackagesDir).into_iter().flatten();
    let mut names: Vec<String> = found.map(|entry| entry.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.retain(|name| Path::new(name).extension().is_some_and(|extension| extension == "nupkg"));
    names
}

#[test]
fn a_newer_release_in_a_signed_feed_downloads_and_passes_its_checks() {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let new = b"0.1.6, packaged".as_slice();
    let server = publish(&[("0.1.5", b"", Reply::file("")), ("0.1.6", new, Reply::file(new))], &pair);

    let (reports, mut reported) = mpsc::channel(128);
    let manager = manager_keeping(&server.base, public(&pair), &installed, &ToKeep::oldest_at(None), reports);
    let found = newest(&manager).unwrap().unwrap();

    assert_eq!(found.TargetFullRelease.Version, "0.1.6");
    assert_eq!(std::fs::read(installed.PackagesDir.join(package_name("0.1.6"))).unwrap(), new);
    assert!(matches!(
        std::iter::from_fn(|| reported.try_recv().ok()).last(),
        Some(Report::Download(Download::Verifying))
    ));

    newest(&manager).unwrap();
    assert!(reported.is_empty(), "no progress for a package already on disk");
}

#[test]
fn a_feed_signed_with_another_key_is_refused_and_nothing_is_downloaded() {
    let (_dir, installed) = installed();
    let new = b"0.1.6, packaged".as_slice();
    let server = publish(&[("0.1.6", new, Reply::file(new))], &key_pair());

    let problem = newest(&manager(&server.base, public(&key_pair()), &installed)).unwrap_err();

    assert_eq!(problem.kind, Kind::Refused(Refusal::Unsigned));
    assert!(server.asked().iter().all(|path| !path.contains(".nupkg")), "{:?}", server.asked());
    assert!(downloaded(&installed).is_empty());
}

#[test]
fn a_feed_of_older_releases_offers_nothing() {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.4", b"0.1.4, packaged", Reply::file("0.1.4, packaged"))], &pair);

    assert!(newest(&manager(&server.base, public(&pair), &installed)).unwrap().is_none());
    assert!(downloaded(&installed).is_empty());
}

#[test]
fn a_package_changed_from_the_one_the_feed_names_is_refused() {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.6", b"0.1.6, packaged", Reply::file("0.1.6, changed!"))], &pair);

    let problem = newest(&manager(&server.base, public(&pair), &installed)).unwrap_err();

    assert_eq!(problem.kind, Kind::Refused(Refusal::NotAsListed));
    assert!(downloaded(&installed).is_empty());
}

#[test]
fn a_package_longer_than_the_feed_says_is_refused() {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.6", b"0.1.6, packaged", Reply::file("0.1.6, packaged, and then some"))], &pair);

    let problem = newest(&manager(&server.base, public(&pair), &installed)).unwrap_err();

    assert_eq!(problem.kind, Kind::Refused(Refusal::TooLong));
    assert!(downloaded(&installed).is_empty());
}

#[test]
fn a_server_that_isnt_there_is_out_of_reach() {
    let (_dir, installed) = installed();

    let problem = newest(&manager(NOWHERE, public(&key_pair()), &installed)).unwrap_err();

    assert_eq!(problem.kind, Kind::Unreachable);
}

/// How many times the server was asked for the update feed, which is once a look.
pub(super) fn feeds_read(server: &Server) -> usize {
    server.asked().iter().filter(|path| *path == CHANNEL).count()
}

#[tokio::test]
async fn asking_looks_again_without_waiting_for_the_next_scheduled_check() {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.5", b"", Reply::file(""))], &pair);
    let state = tempfile::tempdir().unwrap();
    let (look_now, asked) = mpsc::channel(1);
    let (looks, mut looked) = mpsc::channel(1);
    let installation = worker::Installation::new(
        tokio::runtime::Handle::current(),
        update_feed::Sources::new(&server.base),
        public(&pair),
        move || Some(installed.clone()),
        ToKeep::oldest_at(None),
        OutOfReach::in_dir(state.path()),
    );
    let polling = client_core::runtime::spawn_owned(
        &tokio::runtime::Handle::current(),
        installation.keep_looking(Channel::Stable, false, asked, looks),
    );
    for attempt in 1..=2 {
        if attempt == 2 {
            look_now.try_send(()).unwrap();
        }
        let report = waiting::task::for_signal("a completed check", looked.recv()).await.unwrap();
        assert!(matches!(report, Report::Finished { found: Ok(None), .. }));
    }
    drop(look_now);
    waiting::task::for_signal("the polling task to end", polling).await.unwrap();
    assert_eq!(feeds_read(&server), 2);
}

#[test]
fn a_missing_channel_fails_the_check_until_its_first_publication() {
    let pair = key_pair();
    let (body, signature) = channel(&pair, &[asset("0.1.7", b"new", None)]);
    let server = serve(vec![
        (
            CHANNEL.into(),
            vec![Reply::page_with("403 Forbidden", ""), Reply::page_with("404 Not Found", ""), Reply::file(body)],
        ),
        (format!("{CHANNEL}.sig"), vec![Reply::file(signature)]),
        (package_path("0.1.7"), vec![Reply::file("new")]),
    ])
    .unwrap();
    let (_dir, config) = installed();
    let manager = manager(&server.base, public(&pair), &config);

    for _ in 0..2 {
        assert_eq!(newest(&manager).unwrap_err().kind, Kind::Unreachable);
    }
    assert_eq!(server.asked(), [CHANNEL, CHANNEL]);
    assert_eq!(newest(&manager).unwrap().unwrap().TargetFullRelease.Version, "0.1.7");
    assert_eq!(std::fs::read(config.PackagesDir.join(package_name("0.1.7"))).unwrap(), b"new");
    assert_eq!(server.asked().last().unwrap(), "builds/0.1.7/macos-arm64/full.nupkg");
}

#[test]
fn a_missing_signature_a_server_error_and_a_failed_retry_each_stop_the_check() {
    let pair = key_pair();
    let (body, _) = channel(&pair, &[asset("0.1.7", b"new", None)]);
    let missing = Reply::page_with("404 Not Found", "");
    let current = serve(vec![
        (
            CHANNEL.into(),
            vec![
                Reply::file(body.clone()),
                Reply::page_with("503 Unavailable", ""),
                Reply::file(body),
                missing.clone(),
            ],
        ),
        (format!("{CHANNEL}.sig"), vec![missing, Reply::file(vec![0; 64])]),
    ])
    .unwrap();
    let (_dir, config) = installed();
    let manager = manager(&current.base, public(&pair), &config);

    for _ in 0..3 {
        assert_eq!(newest(&manager).unwrap_err().kind, Kind::Unreachable);
    }
    assert_eq!(current.asked().len(), 6);
    assert!(downloaded(&config).is_empty());
}
