use protocol::versions::Versions;

use crate::{Floors, Stranded};

use super::*;

fn feed(json: &str) -> Feed {
    serde_json::from_str(json).unwrap()
}

fn full(version: &str, oldest: u32, newest: u32) -> String {
    format!(r#"{{"Version":"{version}","Type":"Full","WorkerVersions":{{"oldest":{oldest},"newest":{newest}}}}}"#)
}

fn with_hub(version: &str, oldest: u32, newest: u32) -> String {
    let hub = format!(
        r#""Hub":{{"FileName":"Roundhouse-{version}-macos-arm64-hub.tar.gz","Size":9,"SHA1":"A","SHA256":"B"}}"#
    );
    format!(r#"{{"Version":"{version}","Type":"Full","WorkerVersions":{{"oldest":{oldest},"newest":{newest}}},{hub}}}"#)
}

fn updating_from(version: &str, oldest: u32, newest: u32, from: &str) -> String {
    full(version, oldest, newest).replace(r#","Type""#, &format!(r#","UpdatesFrom":"{from}","Type""#))
}

fn with_hub_from(version: &str, oldest: u32, newest: u32, from: &str) -> String {
    with_hub(version, oldest, newest).replace(r#","Type""#, &format!(r#","UpdatesFrom":"{from}","Type""#))
}

fn taken(feed: &Feed, version: &str, workers: Option<u32>) -> Vec<String> {
    let running = Running { version, hub: HubRelease::On(version), workers };
    feed.taking_over(running).map(|release| release.version.to_owned()).collect()
}

fn assets(packages: &[String]) -> Feed {
    feed(&format!(r#"{{"Assets":[{}]}}"#, packages.join(",")))
}

/// `tools/package/test_publish.py` checks the same file, so the two can't name the fields differently.
#[spec_link::spec("updates/installing-a-hub.md", "one-line-typed-on-the-machine-installs-a-hub-as-a-service")]
#[test]
fn the_fixture_the_publisher_s_tests_check_says_its_floors_and_where_its_archive_is() {
    let feed: Feed = serde_json::from_slice(crate::fixture::FEED).unwrap();

    let releases: Vec<_> = feed.releases().collect();

    let archive = HubArchive {
        file_name: "Roundhouse-0.1.1-macos-arm64-hub.tar.gz".into(),
        size: 512,
        sha256: "89ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF01234567".into(),
    };
    let only = Release {
        version: "0.1.1",
        worker_versions: Some(Versions { oldest: 3, newest: 4 }),
        updates_from: Some("0.1.0"),
        hub: Some(&archive),
    };
    assert_eq!(releases, [only]);
}

#[test]
fn a_release_is_its_full_package_and_speaks_what_that_says() {
    let feed = feed(&format!(
        r#"{{"Assets":[{},{{"Version":"0.1.7","Type":"Delta"}},{{"Version":"0.1.5","Type":"Full"}}]}}"#,
        full("0.1.7", 4, 5)
    ));

    let releases: Vec<_> = feed.releases().collect();

    assert_eq!(releases.iter().map(|release| release.version).collect::<Vec<_>>(), ["0.1.7", "0.1.5"]);
    assert!(releases[0].speaks(4) && releases[0].speaks(5) && !releases[0].speaks(3) && !releases[0].speaks(6));
    assert!(!releases[1].speaks(4), "from before releases said, so its hub may not");
}

fn floors(oldest: u32, release: Option<&'static str>) -> Floors {
    Floors { workers: Versions { oldest, newest: oldest + 1 }, release }
}

#[test]
fn only_a_hub_past_the_newest_release_s_workers_strands_its_apps() {
    let feed = feed(&format!(r#"{{"Assets":[{},{}]}}"#, full("0.1.10", 4, 5), full("0.1.9", 3, 4)));

    let stranded = feed.stranded_by(floors(6, None)).unwrap();

    let Some(Stranded::Workers(newest)) = stranded else { panic!("{stranded:?}") };
    assert_eq!(newest.version, "0.1.10", "by version, not as text");
    assert_eq!(feed.stranded_by(floors(5, None)).unwrap(), None);
    assert_eq!(feed.stranded_by(floors(4, None)).unwrap(), None);
}

#[test]
fn a_feed_from_before_releases_said_or_with_none_strands_nothing() {
    let past = floors(9, None);

    assert_eq!(feed(r#"{"Assets":[{"Version":"0.1.5","Type":"Full"}]}"#).stranded_by(past).unwrap(), None);
    assert_eq!(feed(r#"{"Assets":[{"Version":"0.1.5","Type":"Delta"}]}"#).stranded_by(past).unwrap(), None);
    assert_eq!(feed(r#"{"Assets":[]}"#).stranded_by(past).unwrap(), None);
}

#[test]
fn a_version_that_isnt_three_numbers_is_refused() {
    for version in ["0.1", "0.1.5.1", "0.1.x", "0.1.5-beta"] {
        let feed = feed(&format!(r#"{{"Assets":[{}]}}"#, full(version, 3, 4)));

        assert!(feed.stranded_by(floors(3, None)).is_err(), "{version}");
    }
}

/// 0.1.9 is the last whose hub doesn't speak workers of 5, and 0.1.11 the last that doesn't speak 6.
fn across_two_breaks() -> Feed {
    assets(&[full("0.1.8", 3, 4), full("0.1.9", 3, 4), full("0.1.10", 4, 5), full("0.1.11", 4, 5)])
}

#[test]
fn a_floor_strands_apps_unless_it_s_a_release_the_feed_keeps_to_step_to() {
    let feed = across_two_breaks();

    let newer = feed.stranded_by(floors(5, Some("0.1.12"))).unwrap();
    assert!(matches!(newer, Some(Stranded::Release(newest)) if newest.version == "0.1.11"), "{newer:?}");
    assert_eq!(feed.stranded_by(floors(5, Some("0.1.8"))).unwrap(), Some(Stranded::NotKept));
    assert_eq!(feed.stranded_by(floors(5, Some("0.1.9"))).unwrap(), None);
}

#[test]
fn a_floor_is_no_newer_than_the_last_release_before_the_build_s_oldest_workers() {
    let feed = across_two_breaks();

    assert_eq!(feed.stranded_by(floors(5, Some("0.1.9"))).unwrap(), None);
    let past = feed.stranded_by(floors(5, Some("0.1.11"))).unwrap();
    assert!(matches!(past, Some(Stranded::PastTheWorkerStep(Some(last))) if last.version == "0.1.9"), "{past:?}");
    let none_before = feed.stranded_by(floors(4, Some("0.1.9"))).unwrap();
    assert_eq!(none_before, Some(Stranded::PastTheWorkerStep(None)), "no release in the feed is before workers of 4");
}

/// The release a hub on `running` takes, with workers of `oldest` at work.
fn newest_update<'a>(feed: &'a Feed, running: &str, oldest: u32) -> Option<&'a str> {
    feed.hub_updates(running, oldest).unwrap().first().map(|(version, _)| *version)
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-release-offered-is-the-newest-that-the-hub-s-workers-and-the-machines-they-run-on-can-move-to"
)]
#[test]
fn a_hub_s_updates_are_the_newer_releases_with_an_archive_newest_first() {
    let feed = assets(&[with_hub("0.1.9", 3, 4), with_hub("0.1.10", 3, 4), full("0.1.11", 3, 4)]);

    let updates = feed.hub_updates("0.1.8", 3).unwrap();

    let versions: Vec<_> = updates.iter().map(|(version, _)| *version).collect();
    assert_eq!(versions, ["0.1.10", "0.1.9"], "0.1.11 has no archive");
    assert_eq!(updates[0].1.file_name, "Roundhouse-0.1.10-macos-arm64-hub.tar.gz");
}

#[test]
fn a_hub_that_s_the_newest_has_no_update() {
    let feed = assets(&[with_hub("0.1.9", 3, 4), with_hub("0.1.10", 3, 4)]);

    assert_eq!(newest_update(&feed, "0.1.10", 3), None);
    assert_eq!(newest_update(&feed, "0.1.11", 3), None, "newer than any in the feed");
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-release-offered-is-the-newest-that-the-hub-s-workers-and-the-machines-they-run-on-can-move-to"
)]
#[test]
fn a_hub_updates_only_to_a_release_that_speaks_its_oldest_worker() {
    let feed = assets(&[with_hub("0.1.9", 3, 4), with_hub("0.1.10", 4, 5), with_hub("0.1.11", 5, 6)]);

    assert_eq!(newest_update(&feed, "0.1.8", 3), Some("0.1.9"));
    assert_eq!(newest_update(&feed, "0.1.9", 4), Some("0.1.10"));
    assert_eq!(newest_update(&feed, "0.1.10", 4), None, "0.1.11 can't talk to workers of 4");
}

#[test]
fn a_release_is_taken_only_from_the_oldest_release_it_updates_from_or_a_newer_one() {
    let feed = assets(&[full("0.1.9", 3, 4), updating_from("0.1.11", 3, 4, "0.1.10")]);

    assert_eq!(taken(&feed, "0.1.9", None), ["0.1.9"]);
    assert_eq!(taken(&feed, "0.1.10", None), ["0.1.9", "0.1.11"]);
    assert_eq!(taken(&feed, "0.1.100", None), ["0.1.9", "0.1.11"]);
    assert_eq!(taken(&feed, "0.1.10-dirty-20261120234543", None), ["0.1.9"], "not known to be past it");
}

#[test]
fn a_release_is_taken_only_past_both_its_floors() {
    let feed = assets(&[updating_from("0.1.11", 3, 4, "0.1.10"), updating_from("0.1.12", 4, 5, "0.1.9")]);

    assert_eq!(taken(&feed, "0.1.10", Some(3)), ["0.1.11"]);
    assert_eq!(taken(&feed, "0.1.10", Some(4)), ["0.1.11", "0.1.12"]);
    assert_eq!(taken(&feed, "0.1.9", Some(4)), ["0.1.12"]);
    assert!(taken(&feed, "0.1.9", Some(3)).is_empty());
}

#[test]
fn a_release_is_taken_only_from_the_oldest_release_it_updates_from_for_the_hub_too() {
    let feed = assets(&[full("0.1.9", 3, 4), updating_from("0.1.11", 3, 4, "0.1.10")]);
    let taken = |hub| -> Vec<_> {
        feed.taking_over(Running { version: "0.1.10", hub, workers: None }).map(|release| release.version).collect()
    };

    assert_eq!(taken(HubRelease::On("0.1.9")), ["0.1.9"]);
    assert_eq!(taken(HubRelease::On("0.1.10")), ["0.1.9", "0.1.11"]);
    assert_eq!(taken(HubRelease::NotHeard), ["0.1.9"], "not heard from yet");
}

#[test]
fn only_a_hub_on_the_same_release_or_a_newer_one_is_past_every_floor_of_another() {
    let (on, not_heard) = (HubRelease::On, HubRelease::<&str>::NotHeard);

    assert!(on("0.1.10").past_every_floor_of(&on("0.1.9")), "by version, not as text");
    assert!(on("0.1.9").past_every_floor_of(&on("0.1.9")));
    assert!(!on("0.1.9").past_every_floor_of(&on("0.1.10")));
    assert!(on("0.1.9").past_every_floor_of(&not_heard));
    assert!(!not_heard.past_every_floor_of(&on("0.1.9")));
    assert!(!on("4421741972d8").past_every_floor_of(&on("0.1.9")), "a build of a commit is past none");
    assert!(on("0.1.9").past_every_floor_of(&on("4421741972d8")));
}

#[spec_link::spec(
    "updates/updating-a-hub.md",
    "the-release-offered-is-the-newest-that-the-hub-s-workers-and-the-machines-they-run-on-can-move-to"
)]
#[test]
fn a_hub_updates_only_to_a_release_that_updates_from_it() {
    let feed = assets(&[with_hub("0.1.9", 3, 4), with_hub_from("0.1.10", 3, 4, "0.1.9")]);

    assert_eq!(newest_update(&feed, "0.1.8", 3), Some("0.1.9"));
    assert_eq!(newest_update(&feed, "0.1.9", 3), Some("0.1.10"));
}

#[test]
fn a_hub_whose_version_isnt_a_release_s_is_refused() {
    let feed = assets(&[with_hub("0.1.9", 3, 4)]);

    assert!(feed.hub_updates("4421741972d8", 3).is_err(), "a build of a commit, not a release");
    assert!(feed.hub_updates("0.1.8-dirty-20261120234543", 3).is_err());
}

#[test]
fn an_archive_s_checksum_reads_as_its_bytes_in_either_case_and_anything_else_is_refused() {
    let archive = |sha256: &str| HubArchive { file_name: "hub.tar.gz".into(), size: 1, sha256: sha256.into() };
    let lower = "00ff".repeat(16);

    assert_eq!(archive(&lower).sha256_bytes().unwrap(), [0x00, 0xff].repeat(16).as_slice());
    assert_eq!(archive(&lower.to_uppercase()).sha256_bytes().unwrap(), archive(&lower).sha256_bytes().unwrap());
    for bad in ["", "00ff", &format!("{lower}00"), &"zz".repeat(32), &"é".repeat(32), &"+f".repeat(32)] {
        assert!(archive(bad).sha256_bytes().is_err(), "{bad}");
    }
}

#[test]
fn a_build_s_floors_are_said_as_the_publisher_reads_them() {
    let say = |release| serde_json::to_string(&floors(3, release)).unwrap();

    assert_eq!(say(None), r#"{"oldest":3,"newest":4}"#);
    assert_eq!(say(Some("0.1.300")), r#"{"oldest":3,"newest":4,"updatesFrom":"0.1.300"}"#);
}
