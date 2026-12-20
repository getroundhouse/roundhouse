use std::fs;

use serde_json::{Value, json};

use super::bench::{SPEAKS, each, floors, refused, these};
use crate::release::feed::{compact, described, file_name};
use crate::release::prepare::Found;
use crate::release::{bridge, merge, prepare, record, upload};

#[test]
fn a_release_s_full_package_lists_its_hub_s_archive_which_people_also_download() {
    each(|bench| {
        let first = bench.release("0.1.1");
        bench.release("0.1.2");

        if !bench.target.has_hub() {
            assert_eq!(bench.hub_of("0.1.2"), None);
            assert!(!bench.held().iter().any(|(name, _)| name.ends_with("-hub.tar.gz")));
            return;
        }
        let archive = bench.hub_name("0.1.2");
        let hub = bench.hub_of("0.1.2").unwrap();
        assert_eq!(hub, described(&bench.in_bucket(&archive)).unwrap());
        assert_eq!(file_name(&hub).unwrap(), archive);
        let packaged = described(&first.releases().join(bench.hub_name("0.1.1"))).unwrap();
        assert_eq!(bench.hub_of("0.1.1"), Some(packaged));
        let download = format!("Roundhouse-{}-hub.tar.gz", bench.target.name());
        assert_eq!(fs::read(bench.in_bucket(&download)).unwrap(), fs::read(bench.in_bucket(&archive)).unwrap());
    });
}

#[test]
fn a_hub_s_archive_is_published_with_a_signed_record_that_names_its_release() {
    each(|bench| {
        bench.release("0.1.1");
        bench.release("0.1.2");

        if !bench.target.has_hub() {
            assert!(!bench.held().iter().any(|(name, _)| name.contains("-hub.json")));
            return;
        }
        for version in ["0.1.1", "0.1.2"] {
            let name = bench.record_name(version);
            let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
            let (record, signature) = (read(&name), read(&format!("{name}.sig")));
            assert!(bench.key().verify(&record, &signature).is_ok(), "{version}");
            let mut said = bench.hub_of(version).unwrap();
            said["Version"] = json!(version);
            if let Some(worker) = bench.full(version)[0].get("Worker") {
                said["Worker"] = worker.clone();
            }
            assert_eq!(serde_json::from_slice::<Value>(&record).unwrap(), said, "{version}");
        }
    });
}

#[test]
fn a_hub_s_archive_and_its_record_stay_once_its_release_has_left_the_feed() {
    each(|bench| {
        if !bench.target.has_hub() {
            return;
        }
        let first = bench.release_keeping("0.1.1", 2);
        for version in ["0.1.2", "0.1.3"] {
            bench.release_keeping(version, 2);
        }

        assert!(!bench.published().contains(&("0.1.1".to_owned(), "Full".to_owned())));
        let archive = bench.hub_name("0.1.1");
        assert_eq!(fs::read(bench.in_bucket(&archive)).unwrap(), fs::read(first.releases().join(&archive)).unwrap());
        let name = bench.record_name("0.1.1");
        let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
        let (record, signature) = (read(&name), read(&format!("{name}.sig")));
        assert!(bench.key().verify(&record, &signature).is_ok());
        if let Some(worker) = bench.target.worker_archive("0.1.1") {
            let of = update_feed::HubRecord { version: "0.1.1", channel: bench.target.name() };
            let published = of.read(&record, &signature, &bench.key()).unwrap().worker.unwrap();
            assert_eq!(published.file_name, worker);
            assert_eq!(published.sha256, described(&bench.in_bucket(&worker)).unwrap()["SHA256"]);
        }
        let held = described(&bench.in_bucket(&archive)).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&record).unwrap().get("SHA256"), held.get("SHA256"));
    });
}

#[test]
fn a_record_that_isn_t_signed_or_says_another_release_is_refused_before_anything_goes_up() {
    each(|bench| {
        if !bench.target.has_hub() {
            return;
        }
        bench.release("0.1.1");
        let run = bench.packed("0.1.2");
        merge(&run, "0.1.2", 10, &floors(SPEAKS, None)).unwrap();
        bench.sign_file(&run.feed().join(bench.feed()));
        if let Some(older) = bridge(&run, "0.1.2").unwrap() {
            bench.sign_file(&older);
        }
        let uploading = || upload(&bench.bucket(), &run, "0.1.2");

        // First with no record, and then with one the workflow didn't sign.
        refused(uploading(), "the record of 0.1.2's hub archive, isn't signed");
        let written = record(&run, "0.1.2").unwrap().unwrap();
        refused(uploading(), "the record of 0.1.2's hub archive, isn't signed");
        let mut said: Value = serde_json::from_slice(&fs::read(&written).unwrap()).unwrap();
        said["Version"] = json!("0.1.1");
        fs::write(&written, compact(&said).unwrap()).unwrap();
        bench.sign_file(&written);
        refused(uploading(), "should say what the signed feed says of 0.1.2's hub archive");

        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
        assert!(!bench.in_bucket(&bench.package_name("0.1.2", "Full")).exists());
        assert!(!bench.in_bucket(&bench.record_name("0.1.2")).exists());
    });
}

#[test]
fn a_release_after_ones_from_before_hubs_were_published_lists_its_hub_s_archive() {
    each(|bench| {
        bench.before_hubs("0.1.1");
        bench.release("0.1.2");
        let run = bench.release_keeping("0.1.3", 1);

        assert_eq!(bench.published(), these(&[("0.1.3", "Delta"), ("0.1.3", "Full")]));
        assert_eq!(bench.hub_of("0.1.3").is_some(), bench.target.has_hub());
        assert!(!bench.in_bucket(&bench.package_name("0.1.2", "Full")).exists());
        assert_eq!(bench.in_bucket(&bench.hub_name("0.1.2")).exists(), bench.target.has_hub());
        bench.assert_packages_match();
        assert_eq!(prepare(&bench.bucket(), &bench.work(), "0.1.3").unwrap(), Found::Published);
        bench.check(&run, "0.1.3", 1).unwrap();
    });
}

#[test]
fn an_archive_packaging_didn_t_make_or_that_changed_is_refused() {
    each(|bench| {
        if !bench.target.has_hub() {
            return;
        }
        for name in std::iter::once(bench.hub_name("0.1.1")).chain(bench.target.worker_archive("0.1.1")) {
            let run = bench.packed("0.1.1");
            let archive = run.releases().join(&name);
            fs::remove_file(&archive).unwrap();

            let unmade = merge(&run, "0.1.1", 10, &floors(SPEAKS, None));

            refused(unmade, &format!("packaging made no {name}"));
            fs::write(&archive, "hub").unwrap();
            merge(&run, "0.1.1", 10, &floors(SPEAKS, None)).unwrap();
            bench.sign(&run, "0.1.1");
            fs::write(&archive, "changed").unwrap();
            refused(upload(&bench.bucket(), &run, "0.1.1"), "doesn't match the signed feed");
            assert!(!bench.in_bucket(&bench.feed()).exists());
        }
    });
}

#[test]
fn a_version_published_without_its_hub_archive_in_the_bucket_is_refused() {
    each(|bench| {
        if !bench.target.has_hub() {
            return;
        }
        bench.release("0.1.1");
        fs::remove_file(bench.in_bucket(&bench.hub_name("0.1.1"))).unwrap();

        let again = prepare(&bench.bucket(), &bench.work(), "0.1.1");

        refused(again, &format!("{} is published in the feed but missing", bench.hub_name("0.1.1")));
    });
}
