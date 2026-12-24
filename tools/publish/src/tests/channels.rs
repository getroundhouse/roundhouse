use std::fs;
use std::time::Duration;

use fetching::serving::{Reply, serve};
use update_feed::{Channel, ProviderChannels};

use super::bench::{Bench, Dropping, LIST, MAC, SIGNATURE, built};
use crate::checking::Host;
use crate::work::Work;
use crate::{provider_channels, provider_promotion as promotion, providers};

const NAME: &str = "microsandbox";
const VM: &[(&str, u32)] = &[(NAME, 1)];
const RECORD: &str = "channels/providers/microsandbox/macos-arm64.json";

fn snapshot(bench: &Bench) -> Work {
    let work = bench.work(MAC);
    providers::read(&bench.bucket(), &work).unwrap();
    work
}

fn sign(bench: &Bench, name: &str) -> Work {
    let work = snapshot(bench);
    let path = promotion::prepare(&work, name).unwrap().unwrap();
    bench.sign_file(&path);
    work
}

fn promote(bench: &Bench, name: &str) -> Work {
    let work = sign(bench, name);
    promotion::advance(&bench.bucket(), &work, name).unwrap();
    work
}

fn record(bench: &Bench) -> ProviderChannels {
    provider_channels::previous(&snapshot(bench), NAME).unwrap().unwrap()
}

fn archive(version: &str) -> String {
    format!("providers/{NAME}/{version}/{MAC}/provider.tar.gz")
}

#[test]
fn publishing_edge_keeps_stable_until_promotion_and_retains_the_last_archive_for_each_protocol() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    assert!(!bench.in_bucket(RECORD).exists());
    promote(&bench, NAME);
    assert!(promotion::prepare(&snapshot(&bench), NAME).unwrap().is_none());
    bench.release("0.1.2", VM);
    bench.release("0.1.3", VM);
    let offered = record(&bench);
    assert_eq!(offered.on(Channel::Stable).listed[0].version, "0.1.1");
    assert_eq!(offered.on(Channel::Edge).listed[0].version, "0.1.3");
    assert!(bench.in_bucket(&archive("0.1.1")).is_file());
    assert!(!bench.in_bucket(&archive("0.1.2")).exists());

    bench.release("0.1.4", &[(NAME, 2)]);
    promote(&bench, NAME);
    let offered = record(&bench);
    assert_eq!(offered.stable, offered.edge.unwrap());
    assert_eq!(offered.stable.listed.len(), 2);
    assert!(!bench.in_bucket(&archive("0.1.1")).exists());
    for version in ["0.1.3", "0.1.4"] {
        assert!(bench.in_bucket(&archive(version)).is_file());
    }
}

#[test]
fn another_provider_can_ship_an_earlier_build_without_touching_the_first() {
    let bench = Bench::new();
    bench.release("0.1.1", &[("incus", 1), (NAME, 1)]);
    promote(&bench, NAME);
    promote(&bench, "incus");
    bench.release("0.1.4", VM);
    let before = record(&bench);

    let work = bench.release("0.1.3", &[(NAME, 1), ("incus", 1)]);
    assert!(!work.output().join(RECORD).exists());
    promote(&bench, "incus");

    assert_eq!(before, record(&bench));
    let other = provider_channels::previous(&snapshot(&bench), "incus").unwrap().unwrap();
    assert_eq!(other.stable.listed[0].version, "0.1.3");
}

#[test]
fn an_edge_retry_finishes_the_record_even_after_the_compatibility_list_reached_staging() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    promote(&bench, NAME);
    let dropping = Dropping { bucket: bench.bucket(), at: &format!("staging/{RECORD}.sig") };
    assert!(bench.release_on(&dropping, MAC, "0.1.2", &built(VM)).is_err());

    bench.release("0.1.2", VM);
    let offered = record(&bench);
    assert_eq!(offered.stable.listed[0].version, "0.1.1");
    assert_eq!(offered.edge.unwrap().listed[0].version, "0.1.2");
}

#[test]
fn retrying_edge_checks_the_public_archive_again_and_skips_a_superseded_version() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    promote(&bench, NAME);
    bench.release("0.1.2", VM);
    let retry = bench.release("0.1.2", VM);
    let paths = [LIST.to_owned(), SIGNATURE.to_owned(), RECORD.to_owned(), format!("{RECORD}.sig"), archive("0.1.2")];
    let replies = paths.iter().map(|path| (path.clone(), vec![Reply::file(fs::read(bench.in_bucket(path)).unwrap())]));
    let server = serve(replies.collect()).unwrap();

    let check = |version| crate::checking::check(&server.base, &retry, version, 1, Duration::ZERO).unwrap();

    assert!(check("0.1.1").is_empty());
    assert_eq!(check("0.1.2").len(), 1);
    assert_eq!(server.asked(), paths);
}

#[test]
fn an_interrupted_promotion_recovers_the_valid_staged_record_on_the_next_read() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    let work = sign(&bench, NAME);
    let dropping = Dropping { bucket: bench.bucket(), at: &format!("{RECORD}.sig") };

    assert!(promotion::advance(&dropping, &work, NAME).is_err());
    assert!(!bench.in_bucket(&format!("{RECORD}.sig")).exists());
    let retry = snapshot(&bench);

    assert!(promotion::prepare(&retry, NAME).unwrap().is_none());
    assert!(bench.in_bucket(&format!("{RECORD}.sig")).is_file());
}

#[test]
fn an_older_snapshot_or_corrupt_archive_cannot_advance_stable() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    promote(&bench, NAME);
    bench.release("0.1.2", VM);
    let old = sign(&bench, NAME);
    bench.release("0.1.3", VM);
    let current = sign(&bench, NAME);
    let before = record(&bench);

    assert!(promotion::advance(&bench.bucket(), &old, NAME).is_err());
    fs::write(bench.in_bucket(&archive("0.1.3")), "microsandbox 0.1.2").unwrap();
    assert!(promotion::advance(&bench.bucket(), &current, NAME).is_err());
    assert_eq!(record(&bench), before);
}

#[test]
fn the_public_check_reads_the_record_its_signature_and_the_original_archive() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    let work = promote(&bench, NAME);
    let paths = [RECORD.to_owned(), format!("{RECORD}.sig"), archive("0.1.1")];
    let replies = paths.iter().map(|path| (path.clone(), vec![Reply::file(fs::read(bench.in_bucket(path)).unwrap())]));
    let server = serve(replies.collect()).unwrap();

    promotion::check(&Host::new(&server.base, 1, Duration::ZERO), &work, NAME).unwrap();

    assert_eq!(server.asked(), paths);
}

#[test]
fn an_edge_run_that_predates_the_first_promotion_cannot_delete_the_stable_archive() {
    let bench = Bench::new();
    bench.release("0.1.1", VM);
    let work = bench.start("0.1.2", &built(VM));
    providers::list(&work, "0.1.2", &built(VM)).unwrap();
    bench.sign(&work);
    promote(&bench, NAME);

    assert!(providers::upload(&bench.bucket(), &work, "0.1.2").is_err());
    assert!(bench.in_bucket(&archive("0.1.1")).is_file());
    assert_eq!(record(&bench).stable.listed[0].version, "0.1.1");
}

#[test]
fn the_build_comparison_needs_two_matching_signed_edge_selections() {
    use super::bench::{LIST, SIGNATURE};

    let bench = Bench::new();
    bench.release("0.1.1", VM);
    let work = promote(&bench, NAME);
    let old = [LIST, SIGNATURE].map(|path| fs::read(bench.in_bucket(path)).unwrap());
    bench.release("0.1.2", VM);
    let mut replies = Vec::new();
    for (path, previous) in [LIST, SIGNATURE].into_iter().zip(old) {
        let now = fs::read(bench.in_bucket(path)).unwrap();
        replies.push((path.to_owned(), vec![Reply::file(previous), Reply::file(now)]));
    }
    for path in [RECORD.to_owned(), format!("{RECORD}.sig")] {
        let now = fs::read(bench.in_bucket(&path)).unwrap();
        replies.push((path, vec![Reply::file(now)]));
    }
    let server = serve(replies).unwrap();
    let sources = update_feed::Sources::new(&server.base);
    let fetcher = fetching::Fetcher::new(Duration::from_secs(3));
    let published = || crate::provider_plan::published(&sources.target(MAC), MAC, &fetcher, NAME, &work.key);

    assert!(published().is_err());
    assert_eq!(published().unwrap(), "0.1.2");
}
