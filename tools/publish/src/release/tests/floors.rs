use std::fs;

use serde_json::{Value, json};

use super::bench::{Bench, SPEAKS, each, floors, refused, these};
use crate::release::feed::{UPDATES_FROM, WORKER_VERSIONS, text, version_of};
use crate::release::{Floors, Run, merge, rehearse};

/// What each of the published feed's packages says in `field`, by its release and whether it's whole.
fn said(bench: &Bench, field: &str) -> Vec<(String, String, Option<Value>)> {
    let of = |asset: &Value| {
        let (version, kind) = (version_of(asset).unwrap(), text(asset, "Type").unwrap());
        (version.to_owned(), kind.to_owned(), asset.get(field).cloned())
    };
    bench.assets().iter().map(of).collect()
}

fn speaks(oldest: u64, newest: u64) -> Value {
    json!({ "oldest": oldest, "newest": newest })
}

#[test]
fn a_release_s_full_package_says_which_worker_versions_it_updates_from() {
    each(|bench| {
        bench.release("0.1.1");
        bench.release_of("0.1.2", 10, &floors((4, 5), None));

        let expected = [
            ("0.1.1".to_owned(), "Full".to_owned(), Some(speaks(3, 4))),
            ("0.1.2".to_owned(), "Full".to_owned(), Some(speaks(4, 5))),
            ("0.1.2".to_owned(), "Delta".to_owned(), None),
        ];
        assert_eq!(said(bench, WORKER_VERSIONS), expected);
    });
}

#[test]
fn the_last_release_before_each_break_stays_as_its_full_package() {
    each(|bench| {
        for (version, oldest) in [("0.1.1", 3), ("0.1.2", 3), ("0.1.3", 4), ("0.1.4", 4), ("0.1.5", 5), ("0.1.6", 5)] {
            bench.release_of(version, 2, &floors((oldest, oldest + 1), None));
        }

        // 0.1.2's hub is the newest that speaks workers of protocol 3, and 0.1.4's the newest that speaks 4.
        let kept = [
            ("0.1.2", "Full"),
            ("0.1.4", "Full"),
            ("0.1.5", "Delta"),
            ("0.1.5", "Full"),
            ("0.1.6", "Delta"),
            ("0.1.6", "Full"),
        ];
        assert_eq!(bench.published(), these(&kept));
        for version in ["0.1.1", "0.1.2", "0.1.3", "0.1.4", "0.1.5", "0.1.6"] {
            let plan = bench.target.plan(version);
            let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
            let signature = format!("{}.sig", plan.manifest);
            bench.key().verify(&read(&plan.manifest), &read(&signature)).unwrap();
            assert_eq!(bench.in_bucket(&plan.desktop.full).exists(), kept.contains(&(version, "Full")));
            assert_eq!(bench.in_bucket(&plan.desktop.delta).exists(), kept.contains(&(version, "Delta")));
            for item in plan.desktop.downloads {
                let retained = kept.contains(&(version, "Full"));
                assert_eq!(bench.in_bucket(&item.versioned).exists(), retained, "{}", item.versioned);
            }
        }
        bench.assert_packages_match();
    });
}

#[test]
fn a_release_that_skips_a_worker_step_is_refused() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.packed("0.1.2");

        let merged = merge(&run, "0.1.2", 10, &floors((5, 6), None));

        refused(merged, "0.1.2 cannot update from 0.1.1 with Worker 4 running");
        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
    });
}

#[test]
fn what_a_build_says_of_its_floors_is_used_only_as_a_range_and_a_release() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("floors.json");
    let read = |said: &str| {
        fs::write(&path, said).unwrap();
        Floors::read(&path)
    };

    assert_eq!(read("{\"oldest\":3,\"newest\":4}\n").unwrap(), floors(SPEAKS, None));
    let with_a_floor = read("{\"oldest\":3,\"newest\":4,\"updatesFrom\":\"0.1.300\"}\n").unwrap();
    assert_eq!(with_a_floor, floors(SPEAKS, Some("0.1.300")));
    for wrong in [
        r#"{"oldest":4,"newest":3}"#,
        r#"{"newest":4}"#,
        r#"{"oldest":"3","newest":4}"#,
        r#"{"oldest":true,"newest":4}"#,
        r#"{"oldest":0,"newest":4}"#,
        r#"{"oldest":3.5,"newest":4}"#,
        r#"{"oldest":3,"newest":4,"more":5}"#,
        r#"{"oldest":3,"newest":4,"updatesFrom":"0.1"}"#,
        r#"{"oldest":3,"newest":4,"updatesFrom":"0.1.x"}"#,
        r#"{"oldest":3,"newest":4,"updatesFrom":300}"#,
        r#"{"oldest":3,"newest":4,"updatesFrom":null}"#,
        "[3,4]",
        "",
    ] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
    let missing = dir.path().join("missing.json");
    refused(Floors::read(&missing), &format!("the build's floors from {}", missing.display()));
}

#[test]
fn a_release_s_full_package_says_the_oldest_release_it_updates_from_if_it_says_one() {
    each(|bench| {
        // A floor can be no newer than 0.1.1, the last whose hub doesn't speak workers of 5.
        bench.release_of("0.1.1", 10, &floors((3, 4), None));
        bench.release_of("0.1.2", 10, &floors((4, 5), None));
        bench.release_of("0.1.3", 10, &floors((5, 6), Some("0.1.1")));

        let mut fulls = said(bench, UPDATES_FROM);
        fulls.retain(|(_, kind, _)| kind == "Full");
        let expected = [
            ("0.1.1".to_owned(), "Full".to_owned(), None),
            ("0.1.2".to_owned(), "Full".to_owned(), None),
            ("0.1.3".to_owned(), "Full".to_owned(), Some(json!("0.1.1"))),
        ];
        assert_eq!(fulls, expected);
    });
}

#[test]
fn the_newest_release_of_each_floor_stays_as_its_full_package() {
    each(|bench| {
        for (version, oldest, updates_from) in [
            ("0.1.1", 3, None),
            ("0.1.2", 3, None),
            ("0.1.3", 4, None),
            ("0.1.4", 4, None),
            ("0.1.5", 5, None),
            ("0.1.6", 5, Some("0.1.2")),
        ] {
            bench.release_of(version, 1, &floors((oldest, oldest + 1), updates_from));
        }

        // 0.1.2's hub is the newest that speaks workers of protocol 3, and 0.1.4's the newest that speaks 4. 0.1.5 is
        // the newest of 5 that updates from any release, which an app on one before 0.1.2 steps to, and 0.1.6 the
        // newest that updates from 0.1.2.
        let kept = [("0.1.2", "Full"), ("0.1.4", "Full"), ("0.1.5", "Full"), ("0.1.6", "Delta"), ("0.1.6", "Full")];
        assert_eq!(bench.published(), these(&kept));
        bench.assert_packages_match();
    });
}

#[test]
fn a_release_whose_floor_the_feed_doesn_t_keep_to_step_to_is_refused() {
    each(|bench| {
        for version in ["0.1.1", "0.1.2"] {
            bench.release_keeping(version, 1);
        }
        for floor in ["0.1.1", "0.1.3"] {
            let run = bench.packed("0.1.3");

            let merged = merge(&run, "0.1.3", 10, &floors((4, 5), Some(floor)));

            refused(merged, &format!("the feed doesn't keep {floor} for apps to step to"));
        }
        assert_eq!(bench.published(), these(&[("0.1.2", "Delta"), ("0.1.2", "Full")]));
    });
}

#[test]
fn a_floor_newer_than_the_last_release_before_the_oldest_workers_is_refused() {
    each(|bench| {
        bench.release_of("0.1.1", 10, &floors((3, 4), None));
        bench.release_of("0.1.2", 10, &floors((4, 5), None));
        let run = bench.packed("0.1.3");

        // Only an app whose hub runs workers of 5 takes 0.1.3, and 0.1.1's hub runs none, so it updates from 0.1.1.
        let past = merge(&run, "0.1.3", 10, &floors((5, 6), Some("0.1.2")));

        refused(past, "past the last release before Worker 5");
        let run = bench.packed("0.1.3");
        merge(&run, "0.1.3", 10, &floors((5, 6), Some("0.1.1"))).unwrap();
    });
}

#[test]
fn the_first_two_builds_accept_the_original_database_floor_without_republishing_old_packages() {
    each(|bench| {
        let first = bench.packed("0.1.2355");
        refused(merge(&first, "0.1.2355", 10, &floors((7, 8), Some("0.1.870"))), "bridge release");
        refused(merge(&first, "0.1.2355", 10, &floors((5, 6), Some("0.1.871"))), "doesn't keep 0.1.871");
        for version in ["0.1.2355", "0.1.2356"] {
            bench.release_of(version, 10, &floors((5, 6), Some("0.1.870")));
        }
        assert_eq!(bench.published(), these(&[("0.1.2355", "Full"), ("0.1.2356", "Delta"), ("0.1.2356", "Full")]));
        let next = bench.packed("0.1.2357");
        refused(merge(&next, "0.1.2357", 10, &floors((7, 8), Some("0.1.870"))), "cannot update from");
    });
}

#[test]
fn a_rehearsal_reaches_this_build_through_the_last_release_for_worker_6() {
    use update_feed::{Feed, HubRelease, Running};

    each(|bench| {
        let version = "0.1.2550";
        let path = bench.dir().join("floors.json");
        fs::write(&path, serde_json::to_vec(&update_feed::FLOORS).unwrap()).unwrap();
        let build = Floors::read(&path).unwrap();
        let empty = bench.packed(version);
        refused(merge(&empty, version, 10, &build), "bridge release");

        let run = bench.work();
        bench.pack(&run, version);
        let channel = run.feed().join(bench.feed());
        let files = rehearse(Run { dir: run.dir.clone(), ..run }, version, &build).unwrap();

        refused(merge(&run, version, 10, &build), "previous feed isn't signed with the app's key");
        assert!(files.contains(&channel));
        assert!(files.iter().all(|path| path.is_file() && !path.with_added_extension("sig").exists()));
        let feed: Feed = serde_json::from_slice(&fs::read(channel).unwrap()).unwrap();
        let old = Running { version: "0.1.900", hub: HubRelease::On("0.1.900"), workers: Some(6) };
        let mut upgrades = feed.taking_over(old);
        let step = upgrades.next().expect("an upgrade from Worker 6");
        assert!(upgrades.next().is_none());
        assert_eq!(step.worker_versions.unwrap().newest, 7);
        let next = Running { version: step.version, hub: HubRelease::On(step.version), workers: Some(7) };
        let candidate = feed.taking_over(next).find(|release| release.version == version).unwrap();
        assert_eq!(candidate.worker_versions, Some(protocol::versions::Versions { oldest: 7, newest: 8 }));
        assert!(bench.held().is_empty());
    });
}

#[test]
fn a_rehearsal_still_refuses_a_missing_step() {
    let bench = Bench::new(distributions::Target::MacosArm64);
    let version = "0.1.2550";
    let run = bench.packed(version);
    let skipped = u64::from(update_feed::FLOORS.workers.oldest) + 1;
    refused(rehearse(run, version, &floors((skipped, skipped + 1), None)), "cannot update from");
}
