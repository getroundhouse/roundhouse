use std::fs;

use serde_json::json;

use super::bench::{SPEAKS, another_key, each, floors, refused, these};
use crate::release::feed::feed_of;
use crate::release::{Run, merge, prepare, upload};

const UNTRUSTED: &str = "no published feed matches its signature";

#[test]
fn a_feed_changed_in_the_bucket_is_never_signed() {
    each(|bench| {
        bench.release("0.1.1");
        let mut planted = bench.assets();
        planted.push(bench.asset("planted.nupkg", "9.0.0", "Full", "not ours"));
        let planted = feed_of(planted).unwrap();
        fs::write(bench.in_bucket(&bench.feed()), &planted).unwrap();

        // The copy under staging/ still matches its signature, so the release goes ahead from that.
        bench.release("0.1.2");

        assert_eq!(bench.published(), these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full")]));
        for name in [bench.feed(), format!("staging/{}", bench.feed())] {
            fs::write(bench.in_bucket(&name), &planted).unwrap();
        }
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.3"), UNTRUSTED);
    });
}

#[test]
fn a_feed_signed_with_another_key_is_refused() {
    each(|bench| {
        bench.release("0.1.1");
        let run = Run { key: another_key(), ..bench.work() };

        refused(prepare(&bench.bucket(), &run, "0.1.2"), UNTRUSTED);
    });
}

#[test]
fn an_unsigned_feed_is_refused_unless_nothing_was_ever_published() {
    each(|bench| {
        let unsigned = feed_of(vec![bench.asset(&bench.package_name("0.1.1", "Full"), "0.1.1", "Full", "x")]).unwrap();
        crate::signed::write(&bench.in_bucket(&bench.feed()), &unsigned).unwrap();
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), UNTRUSTED);

        fs::remove_file(bench.in_bucket(&bench.feed())).unwrap();
        fs::write(bench.in_bucket(&bench.signature()), [0; 64]).unwrap();
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), UNTRUSTED);

        fs::remove_file(bench.in_bucket(&bench.signature())).unwrap();
        bench.release("0.1.2");
        assert_eq!(bench.published(), these(&[("0.1.2", "Full")]));
    });
}

#[test]
fn a_newest_package_that_isn_t_the_one_in_the_feed_is_refused() {
    each(|bench| {
        bench.release("0.1.1");
        let package = bench.in_bucket(&bench.target.plan("0.1.1").desktop.full);
        fs::write(&package, "changed").unwrap();
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), "doesn't match the feed");

        fs::remove_file(&package).unwrap();
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), "isn't in the bucket");
    });
}

#[test]
fn a_version_no_newer_than_one_published_is_refused_before_anything_is_built() {
    each(|bench| {
        bench.release("0.1.5");
        let run = bench.work();

        refused(prepare(&bench.bucket(), &run, "0.1.4"), "isn't newer than every published release");

        assert!(!run.releases().exists());
        // By its numbers, not its letters.
        bench.release("0.1.10");
        assert_eq!(bench.published(), these(&[("0.1.10", "Delta"), ("0.1.10", "Full"), ("0.1.5", "Full")]));
    });
}

#[test]
fn a_version_that_isn_t_three_numbers_is_refused() {
    each(|bench| {
        for wrong in ["0.1", "0.1.2.3", "0.1.x", "v0.1.2", "0.1.2-rc1", "0..2", ""] {
            refused(prepare(&bench.bucket(), &bench.work(), wrong), "isn't a version this publishes");
        }
    });
}

#[test]
fn a_package_that_isn_t_what_vpk_made_is_refused() {
    each(|bench| {
        let run = bench.packed("0.1.1");
        fs::write(run.releases().join(bench.package_name("0.1.1", "Full")), "changed after vpk").unwrap();

        let merged = merge(&run, "0.1.1", 10, &floors(SPEAKS, None));

        refused(merged, "doesn't match what vpk's feed says");
    });
}

#[test]
fn a_release_vpk_made_no_one_full_package_for_or_that_keeps_no_release_is_refused() {
    each(|bench| {
        let run = bench.packed("0.1.1");

        refused(merge(&run, "0.1.1", 0, &floors(SPEAKS, None)), "has to keep at least the release it publishes");
        refused(merge(&run, "0.1.2", 10, &floors(SPEAKS, None)), "vpk didn't make one full package for 0.1.2");
    });
}

#[test]
fn only_the_feed_as_merged_and_signed_is_uploaded() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.packed("0.1.2");
        let feed = merge(&run, "0.1.2", 10, &floors(SPEAKS, None)).unwrap();
        let merged = fs::read(&feed).unwrap();
        let uploading = || upload(&bench.bucket(), &run, "0.1.2");

        refused(uploading(), "isn't signed");
        bench.sign(&run, "0.1.2");
        let mut longer = merged.clone();
        longer.push(b' ');
        fs::write(&feed, longer).unwrap();
        refused(uploading(), "isn't signed");

        let mut changed: serde_json::Value = serde_json::from_slice(&merged).unwrap();
        changed["Assets"][0]["SHA256"] = json!("0".repeat(64));
        fs::write(&feed, serde_json::to_vec(&changed).unwrap()).unwrap();
        bench.sign(&run, "0.1.2");
        refused(uploading(), "change nothing else");
        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
    });
}

#[test]
fn a_feed_that_adds_another_release_s_packages_is_refused() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.packed("0.1.2");
        let feed = merge(&run, "0.1.2", 10, &floors(SPEAKS, None)).unwrap();
        let mut more: serde_json::Value = serde_json::from_slice(&fs::read(&feed).unwrap()).unwrap();
        more["Assets"].as_array_mut().unwrap().push(bench.asset(
            &bench.package_name("0.1.3", "Full"),
            "0.1.3",
            "Full",
            "not this release's",
        ));
        fs::write(&feed, serde_json::to_vec(&more).unwrap()).unwrap();
        bench.sign(&run, "0.1.2");

        refused(upload(&bench.bucket(), &run, "0.1.2"), "change nothing else");

        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
    });
}

#[test]
fn a_signed_channel_for_another_target_cannot_seed_a_release() {
    let bench = super::bench::Bench::new(distributions::Target::LinuxArm64);
    let other = bench.on(distributions::Target::LinuxAmd64);
    other.release("0.1.1");
    for (source, dest) in [(other.feed(), bench.feed()), (other.signature(), bench.signature())] {
        fs::copy(bench.in_bucket(&source), bench.in_bucket(&dest)).unwrap();
    }
    refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), "wrong signed channel selection");
}
