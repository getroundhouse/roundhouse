use std::fs;

use super::bench::{Bench, Dropping, MAC, archive_name, built, these};
use crate::providers;

const MICROSANDBOX: &[(&str, u32)] = &[("microsandbox", 1)];

#[test]
fn the_list_a_hub_reads_is_the_one_this_writes_of_two_releases() {
    let bench = Bench::new();

    bench.release("0.1.1", MICROSANDBOX);
    bench.release("0.1.2", &[("microsandbox", 2)]);

    // `crates/update-feed` reads the same file, so a hub can't come to read other fields than this writes.
    assert_eq!(fs::read(bench.in_bucket("providers.macos-arm64.json")).unwrap(), update_feed::fixture::PROVIDERS);
}

#[test]
fn a_release_with_a_provider_publishes_a_signed_list_that_names_it_and_its_archive() {
    let bench = Bench::new();

    let work = bench.release("0.1.1", MICROSANDBOX);

    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.1", 1)]));
    assert_eq!(fs::read(bench.in_bucket("providers.macos-arm64.json")).unwrap(), fs::read(work.to_publish()).unwrap());
    assert_eq!(
        bench.published(),
        [
            "Roundhouse-0.1.1-macos-arm64-provider-microsandbox.tar.gz",
            "providers.macos-arm64.json",
            "providers.macos-arm64.json.sig",
            "staging/providers.macos-arm64.json",
            "staging/providers.macos-arm64.json.sig",
        ]
    );
}

#[test]
fn the_next_release_s_provider_takes_the_place_of_the_one_listed_whose_archive_goes() {
    let bench = Bench::new();

    bench.release("0.1.1", MICROSANDBOX);
    bench.release("0.1.2", MICROSANDBOX);

    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1)]));
    assert!(!bench.in_bucket(&archive_name(MAC, "0.1.1", "microsandbox")).exists());
}

#[test]
fn the_last_provider_that_speaks_each_provider_version_stays_listed_with_its_archive() {
    let bench = Bench::new();

    bench.release("0.1.1", MICROSANDBOX);
    bench.release("0.1.2", MICROSANDBOX);
    bench.release("0.1.3", &[("microsandbox", 2)]);
    bench.release("0.1.4", &[("microsandbox", 2)]);

    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1), ("microsandbox", "0.1.4", 2)]));
    assert!(!bench.in_bucket(&archive_name(MAC, "0.1.3", "microsandbox")).exists());
}

#[test]
fn each_of_a_build_s_providers_is_listed_and_one_it_no_longer_has_stays() {
    let bench = Bench::new();

    bench.release("0.1.1", &[("microsandbox", 1), ("incus", 1)]);
    bench.release("0.1.2", MICROSANDBOX);

    assert_eq!(bench.listed(MAC), these(&[("incus", "0.1.1", 1), ("microsandbox", "0.1.2", 1)]));
}

#[test]
fn a_release_of_a_build_with_no_providers_writes_no_list_and_leaves_the_published_one() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let before = bench.published();

    let work = bench.release("0.1.2", &[]);

    assert!(!work.to_publish().exists());
    assert_eq!(bench.published(), before);
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.1", 1)]));
}

#[test]
fn a_release_whose_list_went_up_without_its_signature_is_where_the_next_one_starts() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let dropping = Dropping { bucket: bench.bucket(), at: "providers.macos-arm64.json.sig" };

    let dropped = bench.release_on(&dropping, MAC, "0.1.2", &built(MICROSANDBOX));
    bench.release("0.1.3", &[("microsandbox", 2)]);

    assert!(dropped.is_err_and(|e| e.to_string().contains("dropped while uploading")));
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1), ("microsandbox", "0.1.3", 2)]));
}

#[test]
fn a_platform_s_providers_are_listed_apart_from_another_s() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let mac = fs::read(bench.in_bucket("providers.macos-arm64.json")).unwrap();

    for version in ["0.1.1", "0.1.2"] {
        bench.release_on(&bench.bucket(), "linux-arm64", version, &built(MICROSANDBOX)).unwrap();
    }

    assert_eq!(bench.listed("linux-arm64"), these(&[("microsandbox", "0.1.2", 1)]));
    assert!(bench.in_bucket("Roundhouse-0.1.2-linux-arm64-provider-microsandbox.tar.gz").exists());
    assert_eq!(fs::read(bench.in_bucket("providers.macos-arm64.json")).unwrap(), mac);
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.1", 1)]));
}

#[test]
fn a_file_is_described_by_its_name_its_size_and_its_sha_256_in_lowercase() {
    let described = providers::described("provider.tar.gz", b"microsandbox 0.1.1").unwrap();

    assert_eq!(described.file_name, "provider.tar.gz");
    assert_eq!(described.size, 18);
    assert_eq!(described.sha256, "f11610e9ecbb9db5af6f07e0b19e899dbcc8fd7b97338223247a9f5c11d4dd1e");
}

#[test]
fn a_release_that_one_as_new_was_listed_before_has_no_list_to_sign() {
    let bench = Bench::new();
    bench.release("0.1.2", MICROSANDBOX);

    for overtaken in ["0.1.1", "0.1.2"] {
        let work = bench.start(overtaken, &built(&[("microsandbox", 2)]));

        let list = providers::list(&work, overtaken, &built(&[("microsandbox", 2)])).unwrap();

        assert_eq!(list, None, "{overtaken}");
    }
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1)]));
}
