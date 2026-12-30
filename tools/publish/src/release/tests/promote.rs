use std::fs;
use std::path::Path;

use distributions::Target;
use update_feed::{Channel, Feed, HubRelease, Running};

use super::bench::{Bench, floors};
use crate::release::candidate::{SourceFeed, newest};
use crate::release::feed::{parse_version, version_of};
use crate::release::promote::Job;
use crate::release::{Run, check};
use crate::tests::bench::Dropping;

#[test]
fn only_full_versions_live_everywhere_and_newer_than_stable_qualify() {
    let bench = Bench::new(Target::MacosArm64);
    let pick = |stable| newest(&bench.bucket(), bench.key(), Channel::Edge, stable).unwrap();
    assert_eq!(pick(None), None);
    for target in Target::ALL {
        let jobs = bench.on(target);
        jobs.release("0.1.9");
        jobs.release("0.1.10");
        if target != Target::WinArm64 {
            jobs.release("0.1.11");
        }
    }
    assert_eq!(pick(Some("0.1.9")).as_deref(), Some("0.1.10"));
    assert_eq!(pick(Some("0.1.10")), None);
    let windows = bench.on(Target::WinArm64);
    fs::remove_file(windows.in_bucket(&windows.signature())).unwrap();
    assert!(newest(&bench.bucket(), bench.key(), Channel::Edge, None).is_err());
    fs::remove_file(windows.in_bucket(&windows.feed())).unwrap();
    assert_eq!(pick(None), None);
}

#[test]
fn a_fixed_candidate_keeps_required_steps_and_skips_other_edge_releases_and_their_deltas() {
    let bench = Bench::new(Target::LinuxArm64);
    for (version, oldest) in [("0.1.1", 3), ("0.1.2", 3), ("0.1.3", 4), ("0.1.4", 4), ("0.1.5", 4)] {
        bench.release_of(version, 10, &floors((oldest, oldest + 1), None));
    }
    let edge = SourceFeed::read(&bench.bucket(), bench.key(), bench.target, Channel::Edge).unwrap().unwrap();
    let steps = edge.steps("0.1.4").unwrap();
    assert_eq!(steps.iter().map(|asset| version_of(asset).unwrap()).collect::<Vec<_>>(), ["0.1.2", "0.1.4"]);
    assert!(edge.steps("0.1.6").is_err());
}

fn published() -> Bench {
    let bench = Bench::new(Target::LinuxArm64);
    for target in Target::ALL {
        bench.on(target).release("0.1.1");
    }
    bench
}

#[test]
fn preparing_collects_signed_inputs_and_leaves_the_release_bucket_untouched() {
    let bench = published();
    let held = bench.held();
    let run = bench.work();
    crate::release::candidate::prepare(&bench.bucket(), bench.key(), Channel::Edge, "0.1.1", &run.dir).unwrap();
    assert_eq!(bench.held(), held);
    for target in Target::ALL {
        let plan = target.plan("0.1.1");
        assert!(run.feed().join(plan.manifest).is_file());
        assert!(run.feed().join(target.selection()).is_file());
        assert!(!run.feed().join(plan.desktop.full).exists());
    }
}

#[test]
fn an_incomplete_or_tampered_build_cannot_be_prepared() {
    let bench = published();
    let linux = bench.target.plan("0.1.1");
    let windows = Target::WinArm64.plan("0.1.1");
    let mac = Target::MacosArm64.plan("0.1.1");
    for key in [
        linux.worker.unwrap().key,
        windows.desktop.downloads[0].versioned.clone(),
        mac.hub.unwrap().archive.signed_record,
        format!("{}.sig", windows.manifest),
        linux.desktop.full,
    ] {
        let path = bench.in_bucket(&key);
        let original = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let result =
            crate::release::candidate::prepare(&bench.bucket(), bench.key(), Channel::Edge, "0.1.1", &bench.work().dir);
        assert!(result.is_err(), "{key}");
        fs::write(path, original).unwrap();
    }
}

fn promotion<'a>(bench: &Bench, work: &'a Path) -> Job<'a> {
    Job { work, key: bench.key(), to: Channel::Stable }
}

fn ready(bench: &Bench, version: &str) -> std::path::PathBuf {
    let work = bench.work().dir;
    let selected = promotion(bench, &work).prepare(&bench.bucket(), Channel::Edge, None).unwrap();
    assert_eq!(selected.as_deref(), Some(version));
    for path in promotion(bench, &work).merge(version).unwrap() {
        bench.sign_file(&path);
    }
    work
}

fn stable_feed(bench: &Bench, target: Target) -> Feed {
    // Installed builds already know this path. Changing the reader and publisher together mustn't move it.
    let key = format!("channels/stable/{}.json", target.name());
    let pair = crate::signed::Signed::get(&bench.bucket(), &key).unwrap().unwrap();
    bench.key().verify(&pair.file, &pair.signature).unwrap();
    serde_json::from_slice(&pair.file).unwrap()
}

fn assert_live(bench: &Bench, work: &Path, version: &str) {
    let server = bench.serve();
    let host = crate::checking::Host::new(&server.base, 1, std::time::Duration::ZERO);
    for target in Target::ALL {
        let run = Run { dir: work.to_owned(), target, channel: Channel::Stable, key: bench.key() };
        check(&host, &run, version).unwrap();
        let plan = run.plan(version);
        let feed = stable_feed(bench, target);
        assert!(feed.releases().any(|release| release.version == version));
        let read = |key: &str| fs::read(bench.in_bucket(key)).unwrap();
        for item in plan.desktop.downloads {
            assert_eq!(read(&item.download), read(&item.versioned));
        }
        if let Some(hub) = plan.hub {
            assert_eq!(read(&hub.download), read(&hub.archive.key));
        }
    }
}

#[test]
fn an_older_app_and_hub_can_follow_every_step_on_stable_after_edge_prunes() {
    let bench = Bench::new(Target::LinuxArm64);
    for target in Target::ALL {
        let edge = bench.on(target);
        edge.release_of("0.1.0", 1, &floors((5, 6), None));
        edge.release_of("0.1.1", 1, &floors((5, 6), None));
        edge.release_of("0.1.2", 1, &floors((6, 7), None));
        edge.release_of("0.1.3", 1, &floors((7, 7), Some("0.1.1")));
        edge.release_of("0.1.4", 1, &floors((7, 8), Some("0.1.1")));
        edge.release_of("0.1.5", 1, &floors((8, 9), Some("0.1.1")));
    }
    let work = ready(&bench, "0.1.5");
    promotion(&bench, &work).upload(&bench.bucket(), "0.1.5").unwrap();

    for target in Target::ALL {
        let name = target.name();
        let feed = stable_feed(&bench, target);
        let old = Running { version: "0.1.0", hub: HubRelease::On("0.1.0"), workers: None };
        assert!(!feed.taking_over(old).any(|r| r.version == "0.1.4" || r.version == "0.1.5"), "{name}");
        for (version, oldest, next) in [
            ("0.1.0", 5, "0.1.1"),
            ("0.1.1", 6, "0.1.2"),
            ("0.1.2", 7, "0.1.4"),
            ("0.1.3", 7, "0.1.4"),
            ("0.1.4", 8, "0.1.5"),
        ] {
            let running = Running { version, hub: HubRelease::On(version), workers: Some(oldest) };
            let newest = feed.taking_over(running).map(|r| r.version).max_by_key(|v| parse_version(v).unwrap());
            assert_eq!(newest, Some(next), "{name} from {version}");
            let dir = bench.in_bucket(&format!("builds/{next}/{name}"));
            assert!(dir.join("full.nupkg").is_file(), "{name} {next}");
            if target.has_hub() {
                let updates = feed.hub_updates(version, oldest).unwrap();
                assert_eq!(updates.first().map(|(v, _)| *v), Some(next), "{name} from {version}");
                assert!(dir.join("hub.tar.gz").is_file(), "{name} {next}");
            }
        }
    }
}

#[test]
fn stable_uses_the_selected_build_even_when_edge_moves_before_signing() {
    let bench = published();
    let work = bench.work().dir;
    let candidate = promotion(&bench, &work).prepare(&bench.bucket(), Channel::Edge, None).unwrap().unwrap();
    for target in Target::ALL {
        bench.on(target).release("0.1.2");
    }
    let held = bench.held();
    for path in promotion(&bench, &work).merge(&candidate).unwrap() {
        bench.sign_file(&path);
    }
    promotion(&bench, &work).upload(&bench.bucket(), &candidate).unwrap();
    assert_live(&bench, &work, "0.1.1");
    for (key, bytes) in held {
        assert_eq!(fs::read(bench.in_bucket(&key)).unwrap(), bytes, "{key}");
    }
    let next = ready(&bench, "0.1.2");
    promotion(&bench, &next).upload(&bench.bucket(), "0.1.2").unwrap();
    assert_live(&bench, &next, "0.1.2");
    assert!(promotion(&bench, &bench.work().dir).prepare(&bench.bucket(), Channel::Edge, None).unwrap().is_none());
    assert!(promotion(&bench, &work).upload(&bench.bucket(), "0.1.1").is_err());
}

#[test]
fn a_prune_already_in_progress_can_still_remove_files_that_pass_verification() {
    let bench = published();
    let work = ready(&bench, "0.1.1");
    let before = bench.held();
    bench.release_keeping("0.1.2", 1);
    // Recreate the interval between Edge dropping the candidate and deleting its files.
    for (key, bytes) in before {
        if key.starts_with("builds/") {
            crate::signed::write(&bench.in_bucket(&key), &bytes).unwrap();
        }
    }
    assert!(promotion(&bench, &work).hold(&bench.bucket(), Channel::Edge, "0.1.1").is_err());
    assert!(!bench.in_bucket("staging/qualification/stable.json").exists());
    let result = promotion(&bench, &work).upload(&bench.bucket(), "0.1.1").unwrap_err();
    assert!(result.to_string().contains("lacks 0.1.1"), "{result:#}");
    assert!(promotion(&bench, &work).resume(&bench.bucket(), "0.1.1").is_err());
    assert!(bench.held().iter().all(|(key, _)| !key.starts_with("channels/stable/")));
}

#[test]
fn a_damaged_build_on_the_last_target_leaves_every_public_target_alone() {
    let bench = published();
    let work = ready(&bench, "0.1.1");
    let path = bench.in_bucket(&Target::WinArm64.plan("0.1.1").desktop.full);
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(promotion(&bench, &work).upload(&bench.bucket(), "0.1.1").is_err());
    assert!(bench.held().iter().all(|(key, _)| !key.starts_with("channels/stable/")));
}

#[test]
fn an_edge_signature_cannot_authorize_stable_even_for_the_same_build() {
    let bench = published();
    let work = ready(&bench, "0.1.1");
    let feed = work.join("feed");
    for suffix in ["", ".sig"] {
        let path = |channel| feed.join(format!("channels/{channel}/linux-arm64.json{suffix}"));
        fs::copy(path("edge"), path("stable")).unwrap();
    }
    let before = bench.held();
    assert!(promotion(&bench, &work).upload(&bench.bucket(), "0.1.1").is_err());
    assert_eq!(bench.held(), before);
}

#[test]
fn a_torn_stable_feed_resumes_without_the_original_work_directory_after_edge_prunes() {
    let bench = published();
    let work = ready(&bench, "0.1.1");
    let lost = Dropping { bucket: bench.bucket(), at: "channels/stable/linux-arm64.json.sig" };
    assert!(promotion(&bench, &work).upload(&lost, "0.1.1").is_err());
    fs::remove_dir_all(work).unwrap();
    assert!(promotion(&bench, &bench.work().dir).prepare(&bench.bucket(), Channel::Edge, None).is_err());
    for target in Target::ALL {
        bench.on(target).release_keeping("0.1.2", 1);
    }
    let fresh = bench.work().dir;
    assert!(promotion(&bench, &fresh).resume(&bench.bucket(), "0.1.2").is_err());
    promotion(&bench, &fresh).resume(&bench.bucket(), "0.1.1").unwrap();
    assert_live(&bench, &fresh, "0.1.1");
    let next = ready(&bench, "0.1.2");
    promotion(&bench, &next).upload(&bench.bucket(), "0.1.2").unwrap();
    for target in Target::ALL {
        let old = target.plan("0.1.1");
        assert!(!bench.in_bucket(&old.desktop.full).exists());
        assert!(bench.in_bucket(&old.manifest).exists());
        if let Some(worker) = old.worker {
            assert!(bench.in_bucket(&worker.key).exists());
        }
    }
}

#[test]
fn preparing_an_explicit_candidate_never_signs_a_different_build_or_changed_inputs() {
    let bench = published();
    let work = bench.work().dir;
    let pick = promotion(&bench, &work).prepare(&bench.bucket(), Channel::Edge, Some("0.1.1".into())).unwrap();
    assert_eq!(pick.as_deref(), Some("0.1.1"));
    assert!(promotion(&bench, &work).merge("0.1.2").is_err());
    let manifest = work.join("feed").join(bench.target.plan("0.1.1").manifest);
    fs::write(manifest, b"changed").unwrap();
    assert!(promotion(&bench, &work).merge("0.1.1").is_err());
}

#[test]
fn a_failure_while_staging_never_moves_a_public_feed_and_upload_can_retry() {
    let bench = published();
    let work = ready(&bench, "0.1.1");
    let lost = Dropping { bucket: bench.bucket(), at: "staging/channels/stable/win-arm64.json.sig" };
    assert!(promotion(&bench, &work).upload(&lost, "0.1.1").is_err());
    assert!(promotion(&bench, &work).resume(&bench.bucket(), "0.1.1").is_err());
    assert!(bench.held().iter().all(|(key, _)| !key.starts_with("channels/stable/")));
    promotion(&bench, &work).upload(&bench.bucket(), "0.1.1").unwrap();
    assert_live(&bench, &work, "0.1.1");
}

#[test]
fn a_promotion_cannot_change_channels_between_steps() {
    let bench = published();
    let work = bench.work().dir;
    let job = promotion(&bench, &work);
    let reverse = Job { to: Channel::Edge, ..job };
    assert!(job.prepare(&bench.bucket(), Channel::Stable, None).is_err());
    assert!(reverse.prepare(&bench.bucket(), Channel::Stable, None).is_err());
    job.prepare(&bench.bucket(), Channel::Edge, None).unwrap();
    assert!(reverse.merge("0.1.1").is_err());
    for path in job.merge("0.1.1").unwrap() {
        bench.sign_file(&path);
    }
    let path = work.join("feed").join(Channel::Stable.selection(bench.target.name()));
    let mut feed: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(feed["promotedFrom"], "edge");
    feed["promotedFrom"] = "stable".into();
    fs::write(&path, serde_json::to_vec(&feed).unwrap()).unwrap();
    bench.sign_file(&path);
    let before = bench.held();
    assert!(job.upload(&bench.bucket(), "0.1.1").is_err());
    assert_eq!(bench.held(), before);
}

#[test]
fn a_required_intermediate_release_is_not_the_promoted_version() {
    let bench = Bench::new(Target::LinuxArm64);
    for target in Target::ALL {
        let jobs = bench.on(target);
        jobs.release_of("0.1.0", 1, &floors((6, 7), None));
        jobs.release_of("0.1.1", 1, &floors((6, 7), None));
        jobs.release_of("0.1.2", 1, &floors((7, 7), None));
    }

    let work = ready(&bench, "0.1.2");
    promotion(&bench, &work).upload(&bench.bucket(), "0.1.2").unwrap();

    assert_live(&bench, &work, "0.1.2");
    let run = Run { dir: work, target: bench.target, channel: Channel::Stable, key: bench.key() };
    let bytes = fs::read(bench.in_bucket(&run.selection())).unwrap();
    let stable: update_feed::Feed = serde_json::from_slice(&bytes).unwrap();
    let updates = stable.hub_updates("0.0.9", 6).unwrap();
    assert_eq!(updates.iter().map(|(version, _)| *version).collect::<Vec<_>>(), ["0.1.1"]);
    let error = bench.check(&run, "0.1.1", 1).unwrap_err();
    assert!(error.to_string().contains("expected 0.1.1 at the head of stable"), "{error:#}");
}

#[test]
fn a_held_candidate_can_be_promoted_after_edge_drops_it() {
    let bench = published();
    let work = bench.work().dir;
    let job = promotion(&bench, &work);
    job.prepare(&bench.bucket(), Channel::Edge, None).unwrap();
    job.hold(&bench.bucket(), Channel::Edge, "0.1.1").unwrap();
    assert!(job.unhold(&bench.bucket(), "0.1.2").is_err());
    for target in Target::ALL {
        bench.on(target).release_keeping("0.1.2", 1);
        assert!(bench.in_bucket(&target.plan("0.1.1").desktop.full).exists());
    }
    for path in job.merge("0.1.1").unwrap() {
        bench.sign_file(&path);
    }
    let mac = Target::MacosArm64.app_on("0.1.1", Channel::Stable);
    let hub = mac.hub.unwrap();
    let lost = Dropping { bucket: bench.bucket(), at: &hub.download };
    assert!(job.upload(&lost, "0.1.1").is_err());
    assert!(bench.in_bucket(&mac.desktop.downloads[0].download).exists());
    assert!(!bench.in_bucket(&mac.current).exists());
    assert!(bench.in_bucket("staging/qualification/stable.json").exists());
    fs::remove_dir_all(work).unwrap();
    let fresh = bench.work().dir;
    promotion(&bench, &fresh).resume(&bench.bucket(), "0.1.1").unwrap();
    assert_live(&bench, &fresh, "0.1.1");
    assert!(!bench.in_bucket("staging/qualification/stable.json").exists());
}

#[test]
fn a_failed_qualification_releases_only_packages_that_no_feed_keeps() {
    let bench = published();
    let work = bench.work().dir;
    let job = promotion(&bench, &work);
    job.prepare(&bench.bucket(), Channel::Edge, None).unwrap();
    job.hold(&bench.bucket(), Channel::Edge, "0.1.1").unwrap();
    bench.release_keeping("0.1.2", 1);
    job.unhold(&bench.bucket(), "0.1.1").unwrap();
    for target in Target::ALL {
        let plan = target.plan("0.1.1");
        assert_eq!(bench.in_bucket(&plan.desktop.full).exists(), target != bench.target);
        for item in plan.desktop.downloads {
            assert_eq!(bench.in_bucket(&item.versioned).exists(), target != bench.target);
        }
        assert!(bench.in_bucket(&plan.manifest).exists());
    }
    assert!(bench.held().iter().all(|(key, _)| !key.starts_with("channels/stable/")));
}
