use std::fs;

use distributions::Target;

use super::bench::{Bench, SPEAKS, each, floors, refused, these};
use crate::release::prepare::Found;
use crate::release::{metadata, prepare, upload};
use crate::tests::bench::Dropping;

#[test]
fn the_signing_step_gets_exactly_the_files_the_plan_promises() {
    each(|bench| {
        let version = "0.1.1";
        let run = bench.packed(version);
        let plan = run.target.plan(version);
        let mut expected = vec![run.feed().join(plan.manifest), run.feed().join(plan.current)];
        if let Some(hub) = plan.hub {
            expected.push(run.feed().join(hub.archive.signed_record));
        }

        let files = metadata(&run, version, 10, &floors(SPEAKS, None)).unwrap();

        assert_eq!(files, expected);
        assert!(files.iter().all(|file| file.is_file()));
    });
}

#[test]
fn the_first_release_publishes_a_signed_feed_with_its_package_and_what_people_download() {
    each(|bench| {
        let run = bench.release("0.1.1");

        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
        let signed = fs::read(run.feed().join(bench.feed())).unwrap();
        assert_eq!(fs::read(bench.in_bucket(&bench.feed())).unwrap(), signed);
        bench.assert_packages_match();
        let mut there = vec![bench.signature(), bench.target.plan("0.1.1").desktop.full];
        there.extend(bench.target.downloads("0.1.1").into_iter().map(|item| item.download));
        for name in there {
            assert!(bench.in_bucket(&name).exists(), "{name}");
        }
    });
}

#[test]
fn each_platform_has_what_people_download_for_it() {
    let downloads = |channel: &str| -> Vec<String> {
        Target::named(channel).unwrap().downloads("0.1.1").into_iter().map(|item| item.file).collect()
    };

    assert_eq!(downloads("macos-arm64"), ["Roundhouse-macos-arm64-Portable.zip"]);
    assert_eq!(downloads("win-amd64"), ["Roundhouse-win-amd64-Setup.exe", "Roundhouse-win-amd64-Portable.zip"]);
    assert_eq!(downloads("win-arm64"), ["Roundhouse-win-arm64-Setup.exe", "Roundhouse-win-arm64-Portable.zip"]);
    assert_eq!(downloads("linux-amd64"), ["Roundhouse-linux-amd64.AppImage"]);
    assert_eq!(downloads("linux-arm64"), ["Roundhouse-linux-arm64.AppImage"]);
}

#[test]
fn the_next_release_starts_from_the_newest_full_package_and_adds_to_the_feed() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.work();

        assert_eq!(prepare(&bench.bucket(), &run, "0.1.2").unwrap(), Found::New);

        let newest = bench.package_name("0.1.1", "Full");
        assert_eq!(
            fs::read(run.releases().join(&newest)).unwrap(),
            fs::read(bench.in_bucket(&bench.target.plan("0.1.1").desktop.full)).unwrap()
        );
        let published = fs::read(bench.in_bucket(&bench.feed())).unwrap();
        assert_eq!(fs::read(run.releases().join(bench.target.feed())).unwrap(), published);
        bench.pack(&run, "0.1.2");
        bench.sign_metadata(&run, "0.1.2", 10, &floors(SPEAKS, None)).unwrap();
        upload(&bench.bucket(), &run, "0.1.2").unwrap();
        assert_eq!(bench.published(), these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full")]));
        bench.assert_packages_match();
    });
}

#[test]
fn releases_past_the_newest_few_leave_the_feed_and_their_packages_the_bucket() {
    each(|bench| {
        for version in ["0.1.1", "0.1.2", "0.1.3"] {
            bench.release_keeping(version, 2);
        }

        let kept = [("0.1.2", "Delta"), ("0.1.2", "Full"), ("0.1.3", "Delta"), ("0.1.3", "Full")];
        assert_eq!(bench.published(), these(&kept));
        assert!(!bench.in_bucket(&bench.target.plan("0.1.1").desktop.full).exists());
        let expired = bench.target.plan("0.1.1");
        assert!(bench.in_bucket(&expired.manifest).exists());
        for download in expired.desktop.downloads {
            assert!(!bench.in_bucket(&download.versioned).exists());
            assert!(bench.in_bucket(&download.download).exists());
        }
        bench.assert_packages_match();
    });
}

#[test]
fn a_version_already_published_is_left_as_it_is() {
    each(|bench| {
        bench.release("0.1.1");
        let before = bench.held();
        let run = bench.work();

        assert_eq!(prepare(&bench.bucket(), &run, "0.1.1").unwrap(), Found::Published);

        assert_eq!(bench.held(), before);
        let published = fs::read(bench.in_bucket(&bench.feed())).unwrap();
        assert_eq!(fs::read(run.feed().join(bench.feed())).unwrap(), published);
    });
}

#[test]
fn a_failed_upload_or_copy_leaves_both_feeds_on_the_previous_release_and_a_retry_finishes() {
    for channel in Target::ALL {
        for copy in [false, true] {
            if copy && !channel.has_hub() {
                continue;
            }
            let bench = Bench::new(channel);
            bench.release("0.1.1");
            let feed = bench.feed();
            let before = fs::read(bench.in_bucket(&feed)).unwrap();
            let (at, why) = if copy {
                (channel.plan("0.1.2").hub.unwrap().download, "dropped while copying")
            } else {
                (channel.plan("0.1.2").desktop.full, "dropped while uploading")
            };
            let dropping = Dropping { bucket: bench.bucket(), at: &at };

            refused(bench.release_on(&dropping, "0.1.2", 1, &floors(SPEAKS, None)), why);

            for name in [format!("staging/{feed}"), feed] {
                assert_eq!(fs::read(bench.in_bucket(&name)).unwrap(), before);
            }
            bench.assert_packages_match();
            bench.release_keeping("0.1.2", 1);
            assert_eq!(bench.published(), these(&[("0.1.2", "Delta"), ("0.1.2", "Full")]));
            bench.assert_packages_match();
        }
    }
}

#[test]
fn running_again_after_staging_failed_publishes_the_stored_packages() {
    each(|bench| {
        bench.release("0.1.1");
        let staged = format!("staging/{}", bench.feed());
        let dropping = Dropping { bucket: bench.bucket(), at: &staged };

        let dropped = bench.release_on(&dropping, "0.1.2", 10, &floors(SPEAKS, None));

        refused(dropped, "dropped while uploading");
        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
        bench.release("0.1.2");
        assert_eq!(bench.published(), these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full")]));
        bench.assert_packages_match();
    });
}

#[test]
fn running_again_after_the_feed_went_up_without_its_signature_finishes() {
    each(|bench| {
        bench.release("0.1.1");
        for (version, failing) in [("0.1.2", bench.feed()), ("0.1.3", bench.signature())] {
            let dropping = Dropping { bucket: bench.bucket(), at: &failing };
            refused(bench.release_on(&dropping, version, 10, &floors(SPEAKS, None)), "dropped while uploading");

            assert_eq!(prepare(&bench.bucket(), &bench.work(), version).unwrap(), Found::Published, "{failing}");

            let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
            assert_eq!(read(&bench.feed()), read(&format!("staging/{}", bench.feed())), "{failing}");
            assert!(bench.published().contains(&(version.to_owned(), "Full".to_owned())), "{failing}");
            bench.assert_packages_match();
        }
    });
}

#[test]
fn a_run_starts_from_an_empty_directory() {
    each(|bench| {
        let run = bench.release("0.1.1");

        refused(prepare(&bench.bucket(), &run, "0.1.2"), "start from an empty directory");
    });
}

#[test]
fn a_platform_s_releases_leave_the_others_alone() {
    for channel in Target::ALL {
        for beside in Target::ALL.into_iter().filter(|beside| *beside != channel) {
            let bench = Bench::new(channel);
            let other = bench.on(beside);
            other.release("0.1.1");
            other.release("0.1.2");
            let others = bench.held();

            // The same versions, since each platform publishes every merge, and few enough kept that some are
            // deleted.
            bench.release_keeping("0.1.1", 1);
            bench.release_keeping("0.1.2", 1);

            let on = format!("{} beside {}", channel.name(), beside.name());
            assert_eq!(bench.published(), these(&[("0.1.2", "Delta"), ("0.1.2", "Full")]), "{on}");
            assert!(!bench.in_bucket(&bench.target.plan("0.1.1").desktop.full).exists(), "{on}");
            let now = bench.held();
            for file in others {
                assert!(now.contains(&file), "{} changed, on {on}", file.0);
            }
            assert_eq!(other.published(), these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full")]), "{on}");
        }
    }
}

#[test]
fn no_release_writes_flat_files_or_a_second_feed() {
    each(|bench| {
        bench.release("0.1.1");
        for (name, _) in bench.held() {
            assert!(
                name.starts_with("builds/")
                    || name.starts_with("channels/current/")
                    || name.starts_with("staging/channels/current/"),
                "{name}"
            );
            assert!(!name.contains("releases."), "{name}");
        }
    });
}
