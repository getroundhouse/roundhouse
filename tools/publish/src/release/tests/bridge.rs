use std::fs;

use distributions::Target;

use super::bench::{Bench, each, these};
use crate::release::feed::{assets_of, newest_full, version_of};
use crate::release::{prepare, upload};
use crate::tests::bench::Dropping;

/// Use the same signed format and versioned files the previous publisher wrote.
fn before_edge(bench: &Bench) {
    bench.release("0.1.1");
    for prefix in ["channels", "staging/channels"] {
        let path = bench.in_bucket(&format!("{prefix}/edge/{}.json", bench.target.name()));
        let mut feed: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        feed.as_object_mut().unwrap().remove("channel");
        fs::write(&path, serde_json::to_vec(&feed).unwrap()).unwrap();
        bench.sign_file(&path);
        fs::rename(bench.in_bucket(&format!("{prefix}/edge")), bench.in_bucket(&format!("{prefix}/current"))).unwrap();
    }
}

fn frozen(bench: &Bench) -> Vec<(String, Vec<u8>)> {
    bench.held().into_iter().filter(|(key, _)| key.contains("channels/current/")).collect()
}

#[test]
fn the_first_edge_build_is_the_last_update_older_clients_receive() {
    each(|bench| {
        before_edge(bench);
        assert!(prepare(&bench.bucket(), &bench.work(), "0.1.1").is_err());
        bench.release("0.1.2");
        let bridge = frozen(bench);
        let old = format!("channels/current/{}.json", bench.target.name());
        let read = |key: &str| fs::read(bench.in_bucket(key)).unwrap();
        assert_eq!(read(&old), read(&bench.feed()));
        bench.key().verify(&read(&old), &read(&format!("{old}.sig"))).unwrap();
        assert_eq!(bench.published(), these(&[("0.1.1", "Full"), ("0.1.2", "Delta"), ("0.1.2", "Full")]));
        for (key, bytes) in &bridge {
            assert_eq!(bytes, &read(&key.replace("channels/current/", "channels/edge/")));
        }

        bench.release_keeping("0.1.3", 1);
        bench.release_keeping("0.1.4", 1);
        assert_eq!(frozen(bench), bridge);
        assert!(!bench.in_bucket(&bench.target.plan("0.1.3").desktop.full).exists());
        assert!(bench.in_bucket(&bench.target.plan("0.1.1").desktop.full).exists());
        let plan = bench.target.plan("0.1.2");
        assert!(bench.in_bucket(&plan.desktop.full).exists());
        assert!(bench.in_bucket(&plan.desktop.delta).exists());
        for download in plan.desktop.downloads {
            assert_eq!(read(&format!("channels/current/{}", download.file)), read(&download.versioned));
            assert_ne!(read(&download.download), read(&download.versioned));
        }
        bench.assert_packages_match();
    });
}

#[test]
fn a_later_release_finishes_an_interrupted_bridge_before_advancing_edge() {
    for at in [
        "channels/current/Roundhouse-linux-arm64-hub.tar.gz",
        "staging/channels/current/linux-arm64.json",
        "channels/current/linux-arm64.json.sig",
        "channels/edge/linux-arm64.json",
        "channels/edge/linux-arm64.json.sig",
    ] {
        let bench = Bench::new(Target::LinuxArm64);
        before_edge(&bench);
        if at.starts_with("staging/") {
            // The previous publisher itself stopped halfway through replacing the live pair.
            fs::remove_file(bench.in_bucket("channels/current/linux-arm64.json.sig")).unwrap();
        }
        let dropping = Dropping { bucket: bench.bucket(), at };
        assert!(upload(&dropping, &bench.ready("0.1.2"), "0.1.2").is_err(), "{at}");
        bench.release_keeping("0.1.3", 1);
        let name = "channels/current/linux-arm64.json";
        let read = |key: &str| fs::read(bench.in_bucket(key)).unwrap();
        let feed = read(name);
        bench.key().verify(&feed, &read(&format!("{name}.sig"))).unwrap();
        let assets = assets_of(&feed).unwrap();
        assert_eq!(version_of(newest_full(&assets).unwrap().unwrap()).unwrap(), "0.1.2", "{at}");
        assert_eq!(
            read("channels/current/Roundhouse-linux-arm64-hub.tar.gz"),
            read("builds/0.1.2/linux-arm64/hub.tar.gz")
        );
        assert_eq!(bench.full("0.1.3").len(), 1);
    }
}

#[test]
fn neither_an_invalid_bridge_nor_an_invalid_edge_can_start_a_new_history() {
    let bench = Bench::new(Target::MacosArm64);
    before_edge(&bench);
    for channel in ["edge", "current"] {
        for prefix in ["", "staging/"] {
            let path = bench.in_bucket(&format!("{prefix}channels/{channel}/macos-arm64.json.sig"));
            crate::signed::write(&path, b"bad signature").unwrap();
        }
        assert!(prepare(&bench.bucket(), &bench.work(), "0.1.2").is_err());
        for prefix in ["", "staging/"] {
            fs::remove_file(bench.in_bucket(&format!("{prefix}channels/{channel}/macos-arm64.json.sig"))).unwrap();
        }
    }
}
