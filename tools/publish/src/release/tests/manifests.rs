use std::fs;

use serde_json::{Value, json};

use super::bench::{SPEAKS, each, floors, refused, these};
use crate::release::feed::{assets_of, feed_of, file_matches};
use crate::release::prepare::Found;
use crate::release::{metadata, prepare, upload};
use crate::tests::bench::Dropping;

#[test]
fn each_download_is_a_copy_of_the_file_in_the_signed_build() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.release("0.1.2");
        let plan = bench.target.plan("0.1.2");
        let read = |key: &str| fs::read(bench.in_bucket(key)).unwrap();
        let bytes = read(&plan.manifest);
        bench.key().verify(&bytes, &read(&format!("{}.sig", plan.manifest))).unwrap();
        let build: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(build["target"], bench.target.name());
        assert_eq!(build["version"], "0.1.2");
        assert_eq!(build["delta"]["from"], "0.1.1");
        assert_eq!(bench.full("0.1.2")[0]["Build"], plan.manifest);
        assert_eq!(build["downloads"].as_array().unwrap().len(), plan.desktop.downloads.len());
        for (i, download) in plan.desktop.downloads.iter().enumerate() {
            let file = &build["downloads"][i];
            assert_eq!(file["key"], download.versioned);
            assert_eq!(file["FileName"], download.file);
            assert!(file_matches(&bench.in_bucket(&download.versioned), file).unwrap());
            assert_eq!(read(&download.download), read(&download.versioned));
            assert_eq!(read(&download.download), fs::read(run.releases().join(&download.file)).unwrap());
        }
        let _: update_feed::Feed = serde_json::from_slice(&read(&bench.feed())).unwrap();
    });
}

#[test]
fn a_changed_download_cannot_reach_the_public_url_even_at_the_same_size() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.ready("0.1.2");
        let plan = run.target.plan("0.1.2");
        let download = &plan.desktop.downloads[0].download;
        let before = fs::read(bench.in_bucket(download)).unwrap();
        fs::write(run.releases().join(&plan.desktop.downloads[0].file), &before).unwrap();

        refused(upload(&bench.bucket(), &run, "0.1.2"), "doesn't match the signed");

        assert_eq!(fs::read(bench.in_bucket(download)).unwrap(), before);
        assert!(!bench.in_bucket(&plan.manifest).exists());
        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
    });
}

#[test]
fn retries_after_the_build_is_stored_never_repackage_or_replace_it() {
    each(|bench| {
        bench.release("0.1.1");
        let plan = bench.target.plan("0.1.2");
        let first = bench.ready("0.1.2");
        let competing = bench.ready("0.1.2");
        let dropping = Dropping { bucket: bench.bucket(), at: &plan.desktop.downloads[0].download };
        refused(upload(&dropping, &first, "0.1.2"), "dropped while copying");
        let committed = bench.held();

        refused(upload(&bench.bucket(), &competing, "0.1.2"), "already describes a different build");
        assert_eq!(bench.held(), committed);
        let retry = bench
            .release_packed(&bench.bucket(), "0.1.2", 10, &floors((7, 8), None), |_| panic!("repackaged"))
            .unwrap();

        assert!(!retry.releases().exists());
        for (name, bytes) in committed.iter().filter(|(name, _)| name.starts_with("builds/0.1.2/")) {
            assert_eq!(&fs::read(bench.in_bucket(name)).unwrap(), bytes, "{name}");
        }
        bench.check(&retry, "0.1.2", 1).unwrap();
        bench.assert_packages_match();
    });
}

#[test]
fn a_retry_checks_the_manifest_identity_signature_and_stored_bytes() {
    each(|bench| {
        let first = bench.release("0.1.1");
        let plan = bench.target.plan("0.1.2");
        let dropping = Dropping { bucket: bench.bucket(), at: &plan.desktop.downloads[0].download };
        refused(upload(&dropping, &bench.ready("0.1.2"), "0.1.2"), "dropped while copying");
        let manifest = bench.in_bucket(&plan.manifest);
        let bytes = fs::read(&manifest).unwrap();
        let retry = || prepare(&bench.bucket(), &bench.work(), "0.1.2");
        let earlier = first.feed().join(bench.target.plan("0.1.1").manifest);
        fs::copy(earlier, &manifest).unwrap();
        refused(retry(), "isn't signed");
        bench.sign_file(&manifest);
        refused(retry(), "wrong build");
        fs::write(&manifest, bytes).unwrap();
        bench.sign_file(&manifest);
        assert_eq!(retry().unwrap(), Found::Built);

        let file = &plan.desktop.downloads[0].versioned;
        let old = &bench.target.plan("0.1.1").desktop.downloads[0].versioned;
        fs::copy(bench.in_bucket(old), bench.in_bucket(file)).unwrap();
        let publish = bench.release_on(&bench.bucket(), "0.1.2", 10, &floors(SPEAKS, None));
        refused(publish, "doesn't match the stored build");
        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
    });
}

#[test]
fn a_stale_job_cannot_roll_back_a_newer_release_or_its_downloads() {
    each(|bench| {
        bench.release("0.1.1");
        let stale = bench.ready("0.1.2");
        bench.release("0.1.3");
        let latest = bench.held();

        refused(upload(&bench.bucket(), &stale, "0.1.2"), "feed changed since prepare");
        let older = bench.release("0.1.1");
        bench.check(&older, "0.1.1", 1).unwrap();
        assert_eq!(bench.held(), latest);
    });
}

#[test]
fn a_retry_after_an_intervening_release_omits_the_delta_from_a_different_base() {
    each(|bench| {
        bench.release("0.1.1");
        let dropping = Dropping { bucket: bench.bucket(), at: &format!("staging/{}", bench.feed()) };
        refused(upload(&dropping, &bench.ready("0.1.3"), "0.1.3"), "dropped while uploading");
        bench.release("0.1.2");
        let retry = bench.release("0.1.3");

        assert!(!bench.in_bucket(&bench.package_name("0.1.3", "Delta")).exists());
        assert!(!bench.in_bucket(&bench.target.plan("0.1.3").desktop.delta).exists());
        bench.check(&retry, "0.1.3", 1).unwrap();
        fs::remove_file(bench.in_bucket(&bench.signature())).unwrap();
        let restored = bench.release("0.1.3");
        bench.check(&restored, "0.1.3", 1).unwrap();
        assert_eq!(
            bench.published(),
            these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full"), ("0.1.3", "Full")])
        );
        bench.assert_packages_match();
    });
}

#[test]
fn interrupted_first_publication_recovers_on_either_side_of_the_manifest() {
    each(|bench| {
        let plan = bench.target.plan("0.1.1");
        let dropping = Dropping { bucket: bench.bucket(), at: &plan.manifest };
        refused(upload(&dropping, &bench.ready("0.1.1"), "0.1.1"), "dropped while uploading");
        assert_eq!(prepare(&bench.bucket(), &bench.work(), "0.1.1").unwrap(), Found::New);
        let staging = format!("staging/{}", bench.signature());
        let dropping = Dropping { bucket: bench.bucket(), at: &staging };
        refused(upload(&dropping, &bench.ready("0.1.1"), "0.1.1"), "dropped while uploading");

        assert_eq!(prepare(&bench.bucket(), &bench.work(), "0.1.1").unwrap(), Found::Built);
        let retry = bench.release("0.1.1");
        bench.check(&retry, "0.1.1", 1).unwrap();
    });
}

#[test]
fn packaging_cannot_name_another_targets_package_or_inject_an_archive() {
    each(|bench| {
        let run = bench.packed("0.1.1");
        let feed = run.releases().join(bench.target.feed());
        let original = assets_of(&fs::read(&feed).unwrap()).unwrap();
        for (field, value) in [("FileName", json!("../other.nupkg")), ("Worker", json!({"FileName":"other"}))] {
            let mut forged = original.clone();
            forged[0][field] = value;
            fs::write(&feed, feed_of(forged).unwrap()).unwrap();
            refused(metadata(&run, "0.1.1", 10, &floors(SPEAKS, None)), "unexpected Full package");
        }
    });
}

#[test]
fn staging_cannot_make_a_damaged_build_public() {
    each(|bench| {
        bench.release("0.1.1");
        let dropping = Dropping { bucket: bench.bucket(), at: &bench.feed() };
        refused(upload(&dropping, &bench.ready("0.1.2"), "0.1.2"), "dropped while uploading");
        let name = bench.in_bucket(&bench.target.plan("0.1.2").desktop.full);
        let mut changed = fs::read(&name).unwrap();
        changed[0] ^= 1;
        fs::write(name, changed).unwrap();

        refused(prepare(&bench.bucket(), &bench.work(), "0.1.2"), "doesn't match the stored build");
        let live = fs::read(bench.in_bucket(&bench.feed())).unwrap();
        assert_eq!(assets_of(&live).unwrap().len(), 1);
    });
}

#[test]
fn the_public_host_must_serve_the_signed_manifest_and_both_download_names() {
    each(|bench| {
        let run = bench.release("0.1.1");
        let plan = bench.target.plan("0.1.1");
        let versioned = &plan.desktop.downloads[0].versioned;
        let alias = &plan.desktop.downloads[0].download;
        for name in [versioned, alias] {
            let path = bench.in_bucket(name);
            let original = fs::read(&path).unwrap();
            fs::remove_file(&path).unwrap();
            refused(bench.check(&run, "0.1.1", 1), &format!("{name} is missing"));
            fs::write(&path, original).unwrap();
        }
        fs::write(bench.in_bucket(&plan.manifest), "changed").unwrap();
        refused(bench.check(&run, "0.1.1", 1), "doesn't serve the build manifest");
        refused(prepare(&bench.bucket(), &bench.work(), "0.1.1"), "isn't signed");
    });
}

#[test]
fn the_channel_identifies_the_signed_build_and_serves_its_update_history() {
    each(|bench| {
        bench.release("0.1.1");
        bench.release("0.1.2");
        let target = bench.target.name();
        let key = format!("channels/edge/{target}.json");
        let read = |name: &str| fs::read(bench.in_bucket(name)).unwrap();
        let selection = read(&key);
        bench.key().verify(&selection, &read(&format!("{key}.sig"))).unwrap();
        let manifest = format!("builds/0.1.2/{target}/manifest.json");
        let checksum = crate::release::feed::sha256(&read(&manifest));
        let actual: Value = serde_json::from_slice(&selection).unwrap();
        assert_eq!(
            actual,
            json!({"channel":"edge","Assets":bench.assets(),"version":"0.1.2", "target":target, "manifest":manifest, "sha256":checksum})
        );
        let build: Value = serde_json::from_slice(&read(&manifest)).unwrap();
        let files = [&build["full"], &build["delta"]["package"], &build["hub"], &build["worker"]];
        for file in files.into_iter().chain(build["downloads"].as_array().unwrap()).filter(|f| !f.is_null()) {
            let stored = file["key"].as_str().unwrap();
            assert!(stored.starts_with(&format!("builds/0.1.2/{target}/")));
            assert!(file_matches(&bench.in_bucket(stored), file).unwrap());
            assert!(!bench.in_bucket(file["FileName"].as_str().unwrap()).exists());
        }
    });
}

#[test]
fn recovery_repairs_the_interrupted_selection_without_signing_or_repackaging() {
    each(|bench| {
        bench.release("0.1.1");
        let plan = bench.target.plan("0.1.2");
        let dropping = Dropping { bucket: bench.bucket(), at: &format!("{}.sig", plan.current) };
        let run = bench.ready("0.1.2");
        refused(upload(&dropping, &run, "0.1.2"), "dropped while uploading");
        refused(bench.check(&run, "0.1.2", 1), "doesn't serve the feed");

        let retry = bench.work();
        assert_eq!(prepare(&bench.bucket(), &retry, "0.1.2").unwrap(), Found::Published);
        bench.check(&retry, "0.1.2", 1).unwrap();
        assert_eq!(fs::read(bench.in_bucket(&plan.current)).unwrap(), fs::read(run.feed().join(plan.current)).unwrap());
    });
}

#[test]
fn a_selection_signed_for_another_build_is_refused_before_upload() {
    each(|bench| {
        let earlier = bench.release("0.1.1");
        let before = bench.held();
        let next = bench.ready("0.1.2");
        let current = bench.target.plan("0.1.2").current;
        for name in [&current, &format!("{current}.sig")] {
            fs::copy(earlier.feed().join(name), next.feed().join(name)).unwrap();
        }
        refused(upload(&bench.bucket(), &next, "0.1.2"), "wrong signed channel selection");
        assert_eq!(bench.held(), before);
    });
}

#[test]
fn the_next_build_stages_the_versioned_package_under_its_velopack_basename() {
    each(|bench| {
        bench.release("0.1.1");
        let name = bench.package_name("0.1.1", "Full");
        assert!(!bench.in_bucket(&name).exists());
        let run = bench.work();
        assert_eq!(prepare(&bench.bucket(), &run, "0.1.2").unwrap(), Found::New);
        let original = bench.in_bucket(&bench.target.plan("0.1.1").desktop.full);
        assert_eq!(fs::read(run.releases().join(name)).unwrap(), fs::read(original).unwrap());
    });
}

#[test]
fn the_next_release_finishes_a_staged_feed_before_reusing_staging() {
    each(|bench| {
        bench.release("0.1.1");
        let interrupted = bench.ready("0.1.2");
        let dropping = Dropping { bucket: bench.bucket(), at: &bench.signature() };
        refused(upload(&dropping, &interrupted, "0.1.2"), "dropped while uploading");

        let next = bench.ready("0.1.3");
        bench.check(&interrupted, "0.1.2", 1).unwrap();
        upload(&bench.bucket(), &next, "0.1.3").unwrap();
        bench.check(&next, "0.1.3", 1).unwrap();
    });
}

#[test]
fn a_failed_archive_upload_leaves_the_previous_downloads_and_no_new_hub_record() {
    each(|bench| {
        let Some(hub) = bench.target.plan("0.1.2").hub else { return };
        bench.release("0.1.1");
        let plan = bench.target.plan("0.1.2");
        let read = |key: &str| fs::read(bench.in_bucket(key)).unwrap();
        let desktop = &plan.desktop.downloads[0].download;
        let previous = (read(desktop), read(&hub.download));
        let dropping = Dropping { bucket: bench.bucket(), at: &hub.archive.key };
        refused(upload(&dropping, &bench.ready("0.1.2"), "0.1.2"), "dropped while uploading");
        assert!(!bench.in_bucket(&hub.archive.signed_record).exists());
        assert_eq!((read(desktop), read(&hub.download)), previous);
    });
}
