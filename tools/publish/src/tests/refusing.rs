use std::fs;

use update_feed::Providers;

use super::bench::{Bench, LIST, MAC, archive_name, built, these};
use crate::providers;

const MICROSANDBOX: &[(&str, u32)] = &[("microsandbox", 1)];

fn refused<T>(done: anyhow::Result<T>, why: &str) {
    let said = done.err().map_or_default(|e| format!("{e:#}"));
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

#[test]
fn a_list_changed_in_the_bucket_is_never_started_from() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let changed = fs::read_to_string(bench.in_bucket(LIST)).unwrap().replace("0.1.1", "0.1.0");
    for name in [LIST.to_owned(), format!("staging/{LIST}")] {
        fs::write(bench.in_bucket(&name), &changed).unwrap();
    }

    let read = providers::read(&bench.bucket(), &bench.work(MAC));

    refused(read, "no published list of providers matches its signature");
}

#[test]
fn a_list_changed_where_hubs_read_it_leaves_the_staged_one_to_start_from() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    fs::write(bench.in_bucket(LIST), "{}").unwrap();

    bench.release("0.1.2", MICROSANDBOX);

    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1)]));
}

#[test]
fn a_run_reads_the_published_list_once_into_an_empty_folder() {
    let bench = Bench::new();
    let work = bench.release("0.1.1", MICROSANDBOX);

    refused(providers::read(&bench.bucket(), &work), "start from an empty one");
}

#[test]
fn a_list_that_isn_t_signed_or_changes_more_than_this_release_s_providers_is_refused() {
    let bench = Bench::new();
    bench.release("0.1.1", &[("microsandbox", 1), ("incus", 1)]);
    let before = bench.published();
    let work = bench.start("0.1.2", &built(MICROSANDBOX));
    let list = providers::list(&work, "0.1.2", &built(MICROSANDBOX)).unwrap().pop().unwrap();
    let upload = || providers::upload(&bench.bucket(), &work, "0.1.2");
    let written: Providers = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    let write = |listed: Vec<update_feed::PublishedProvider>| {
        fs::write(&list, Providers { listed }.to_json().unwrap()).unwrap();
        bench.sign(&work);
    };

    refused(upload(), "isn't signed with the feed's key");

    // Signed, but not what was written: it drops the provider this release doesn't have.
    write(written.listed.iter().filter(|provider| provider.name != "incus").cloned().collect());
    refused(upload(), "and change nothing else");

    // Or it lists this release's provider as another release's.
    let mut another = written.listed.clone();
    another[1].version = "0.1.3".to_owned();
    write(another);
    refused(upload(), "and change nothing else");

    // Or it names an archive packaging wouldn't.
    let mut elsewhere = written.listed.clone();
    elsewhere[1].archive.file_name = "../provider.tar.gz".to_owned();
    write(elsewhere);
    refused(upload(), "unexpected provider archive");

    let mut duplicate = written.listed.clone();
    let mut other = duplicate[1].clone();
    other.provider_version += 1;
    duplicate.push(other);
    write(duplicate);
    refused(upload(), "listed twice");

    assert_eq!(bench.published(), before);
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.1", 1), ("incus", "0.1.1", 1)]));
}

#[test]
fn an_unsafe_archive_key_is_refused_even_in_a_signed_staged_list() {
    let bench = Bench::new();
    let built = built(MICROSANDBOX);
    let work = bench.start("0.1.1", &built);
    let list = providers::list(&work, "0.1.1", &built).unwrap().pop().unwrap();
    let mut providers: Providers = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    providers.listed[0].name = "../incus".into();
    providers.listed[0].archive.file_name = archive_name(MAC, "0.1.1", "../incus");
    fs::write(&list, providers.to_json().unwrap()).unwrap();
    bench.sign(&work);

    refused(providers::upload(&bench.bucket(), &work, "0.1.1"), "invalid provider name");
    assert!(bench.published().is_empty());

    let (pair, _) = work.signed().unwrap();
    pair.put(&bench.bucket(), &format!("staging/{LIST}")).unwrap();
    refused(providers::read(&bench.bucket(), &bench.work(MAC)), "invalid provider name");
    assert!(!bench.in_bucket(LIST).exists());
}

#[test]
fn an_upload_cannot_replace_a_list_that_advanced_after_the_run_read_it() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let built = built(MICROSANDBOX);
    let work = bench.start("0.1.2", &built);
    providers::list(&work, "0.1.2", &built).unwrap();
    bench.sign(&work);
    bench.release("0.1.3", MICROSANDBOX);
    let before = bench.published();

    refused(providers::upload(&bench.bucket(), &work, "0.1.2"), "provider list changed since read");

    assert_eq!(bench.published(), before);
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.3", 1)]));
}

#[test]
fn a_signed_list_for_an_older_build_cannot_roll_back_the_current_provider() {
    let bench = Bench::new();
    let work = bench.release("0.1.1", MICROSANDBOX);
    let newer = bench.release("0.1.2", MICROSANDBOX);
    let (pair, _) = newer.signed().unwrap();
    work.keep_published(&pair).unwrap();
    let before = bench.published();

    refused(providers::upload(&bench.bucket(), &work, "0.1.1"), "and change nothing else");

    assert_eq!(bench.published(), before);
    assert_eq!(bench.listed(MAC), these(&[("microsandbox", "0.1.2", 1)]));
}

#[test]
fn a_provider_s_archive_packaging_didn_t_make_or_that_changed_is_refused() {
    let bench = Bench::new();
    let work = bench.start("0.1.1", &[]);

    refused(providers::list(&work, "0.1.1", &built(MICROSANDBOX)), "packaging made no Roundhouse-0.1.1-macos-arm64");

    Bench::pack(&work, "0.1.1", &built(MICROSANDBOX));
    providers::list(&work, "0.1.1", &built(MICROSANDBOX)).unwrap();
    bench.sign(&work);
    fs::write(work.archive(&archive_name(MAC, "0.1.1", "microsandbox")), "another provider").unwrap();

    refused(providers::upload(&bench.bucket(), &work, "0.1.1"), "doesn't match the signed list");
    assert!(bench.published().is_empty());
}

#[test]
fn a_version_that_isn_t_a_release_s_is_refused() {
    let bench = Bench::new();
    let work = bench.start("a commit", &built(MICROSANDBOX));

    refused(providers::list(&work, "a commit", &built(MICROSANDBOX)), "isn't a version");
}
