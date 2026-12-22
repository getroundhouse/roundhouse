//! The feed and the record `crates/update-feed` reads in its tests, which are what this writes, so the two sides
//! can't come to disagree on a name or a form.

use std::fs;
use std::path::Path;

use distributions::Target;
use serde_json::{Value, json};
use update_feed::{HubRecord, fixture};

use super::bench::floors;
use crate::release::feed::{HUB, UPDATES_FROM, WORKER_VERSIONS, assets_of, described, feed_of, file_name, newest_full};
use crate::release::record::signed_record;
use crate::release::{Run, record};
use crate::signed::write;

const FEED: &str = "releases.macos-arm64.json";
const RECORD: &str = "Roundhouse-0.1.1-macos-arm64-hub.json";

/// One of the fixture's files that `crates/update-feed` doesn't hand out.
fn fixture_s(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/update-feed/fixture").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn mac() -> Target {
    Target::named("macos-arm64").unwrap()
}

#[test]
fn the_feed_the_app_reads_is_written_as_this_writes_one() {
    let assets = assets_of(fixture::FEED).unwrap();

    // Each field where vpk and `merge` put it, with nothing between them.
    assert_eq!(feed_of(assets).unwrap(), fixture::FEED.trim_ascii_end());
    assert_eq!(mac().feed(), FEED);
}

#[test]
fn the_feed_the_app_reads_names_a_release_s_floors_as_this_writes_them() {
    let assets = assets_of(fixture::FEED).unwrap();
    let full = newest_full(&assets).unwrap().unwrap();
    let mut said = json!({});

    floors((3, 4), Some("0.1.0")).say_on(&mut said);

    // Under another name, every app that steps would drop every release, or step past every floor.
    for field in [WORKER_VERSIONS, UPDATES_FROM] {
        assert!(said.get(field).is_some(), "{field}");
        assert_eq!(full.get(field), said.get(field), "{field}");
    }
}

#[test]
fn the_feed_the_app_and_a_hub_read_lists_the_hub_s_archive_as_this_writes_it() {
    let assets = assets_of(fixture::FEED).unwrap();
    let hub = newest_full(&assets).unwrap().unwrap().get(HUB).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join(mac().plan("0.1.1").hub.unwrap().archive.file);
    fs::write(&archive, "hub").unwrap();
    let fields = |of: &Value| -> Vec<String> {
        let Value::Object(fields) = of else { panic!("{of:?} isn't an object") };
        let mut names: Vec<String> = fields.keys().cloned().collect();
        names.sort_unstable();
        names
    };

    assert_eq!(fields(hub), fields(&described(&archive).unwrap()));
    assert_eq!(file_name(hub).unwrap(), "Roundhouse-0.1.1-macos-arm64-hub.tar.gz");
}

#[test]
fn the_record_a_hub_reads_is_the_one_this_writes_of_the_fixture_s_release() {
    let dir = tempfile::tempdir().unwrap();
    let run = Run { dir: dir.path().to_owned(), target: mac(), channel: update_feed::Channel::Edge, key: fixture::KEY };
    write(&run.feed().join(mac().selection()), fixture::FEED).unwrap();

    let written = record(&run, "0.1.1").unwrap().unwrap();

    // By the name a hub builds, and signed as the fixture's is, since Ed25519 signs the same bytes the same way.
    let of = HubRecord { version: "0.1.1", channel: "macos-arm64" };
    let key = "builds/0.1.1/macos-arm64/hub.json";
    assert_eq!(written, run.feed().join(key));
    assert_eq!(of.name(), key);
    assert_eq!(fs::read(&written).unwrap(), fixture_s(RECORD));
    let signature = fixture_s(&format!("{RECORD}.sig"));
    write(&run.feed().join(format!("{key}.sig")), &signature).unwrap();
    let (name, signed) = signed_record(&run, "0.1.1", fixture::FEED).unwrap().unwrap();
    assert_eq!(name, key);
    let archive = of.read(&signed.file, &signed.signature, &fixture::KEY).unwrap();
    assert_eq!(archive.hub.file_name, mac().plan("0.1.1").hub.unwrap().archive.file);
}
