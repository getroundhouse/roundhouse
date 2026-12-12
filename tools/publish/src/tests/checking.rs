use std::fs;
use std::time::Duration;

use fetching::serving::{Reply, Server, serve};

use super::bench::{Bench, MAC, archive_name};
use crate::checking::check;

const MICROSANDBOX: &[(&str, u32)] = &[("microsandbox", 1)];
const LIST: &str = "providers.macos-arm64.json";
const SIGNATURE: &str = "providers.macos-arm64.json.sig";

/// A host that serves each path's replies in turn, then its last one from then on.
fn host(paths: Vec<(&str, Vec<Vec<u8>>)>) -> Server {
    let replies = |bodies: Vec<Vec<u8>>| -> Vec<Reply> { bodies.into_iter().map(Reply::file).collect() };
    serve(paths.into_iter().map(|(path, bodies)| (path.to_owned(), replies(bodies))).collect()).unwrap()
}

fn refused(done: anyhow::Result<Vec<String>>, why: &str) {
    let said = done.err().map_or_default(|e| format!("{e:#}"));
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

#[test]
fn the_check_reads_the_list_and_the_release_s_providers_where_hubs_do() {
    let bench = Bench::new();
    bench.release("0.1.1", MICROSANDBOX);
    let work = bench.release("0.1.2", &[("microsandbox", 2)]);
    let newest = archive_name(MAC, "0.1.2", "microsandbox");
    let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
    let host = host(vec![
        (LIST, vec![read(LIST)]),
        (SIGNATURE, vec![read(SIGNATURE)]),
        (newest.as_str(), vec![read(&newest)]),
    ]);

    let served = check(&format!("{}/", host.base), &work, "0.1.2", 1, Duration::ZERO).unwrap();

    let older = archive_name(MAC, "0.1.1", "microsandbox");
    assert_eq!(served, [format!("0.1.1 microsandbox {older} 18"), format!("0.1.2 microsandbox {newest} 18")]);
    assert_eq!(host.asked(), [LIST, SIGNATURE, newest.as_str()]);
}

#[test]
fn a_host_still_serving_the_last_list_is_asked_again_and_refused_once_its_tries_are_up() {
    let bench = Bench::new();
    let first = bench.release("0.1.1", MICROSANDBOX);
    let last = fs::read(first.to_publish()).unwrap();
    let work = bench.release("0.1.2", MICROSANDBOX);
    let newest = archive_name(MAC, "0.1.2", "microsandbox");
    let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
    let catching_up = host(vec![
        (LIST, vec![last.clone(), read(LIST)]),
        (SIGNATURE, vec![read(SIGNATURE)]),
        (newest.as_str(), vec![read(&newest)]),
    ]);
    let stale = host(vec![(LIST, vec![last]), (SIGNATURE, vec![read(SIGNATURE)])]);

    let caught_up = check(&catching_up.base, &work, "0.1.2", 2, Duration::ZERO);
    let never = check(&stale.base, &work, "0.1.2", 2, Duration::ZERO);

    assert_eq!(caught_up.unwrap().len(), 1);
    assert_eq!(catching_up.asked(), [LIST, LIST, SIGNATURE, newest.as_str()]);
    refused(never, "doesn't serve the list of providers this run published");
    assert_eq!(stale.asked(), [LIST, LIST]);
}

#[test]
fn a_provider_a_hub_wouldn_t_get_as_the_list_describes_it_is_refused() {
    let bench = Bench::new();
    let work = bench.release("0.1.1", MICROSANDBOX);
    let archive = archive_name(MAC, "0.1.1", "microsandbox");
    let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
    let list = || vec![(LIST, vec![read(LIST)]), (SIGNATURE, vec![read(SIGNATURE)])];
    let missing = host(list());
    let mut with_another = list();
    with_another.push((archive.as_str(), vec![b"microsandbox 0.1.0".to_vec()]));
    let another = host(with_another);

    refused(check(&missing.base, &work, "0.1.1", 1, Duration::ZERO), "isn't served");
    refused(check(&another.base, &work, "0.1.1", 1, Duration::ZERO), "isn't the archive the list describes");
}
