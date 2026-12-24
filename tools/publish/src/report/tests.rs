use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;

use distributions::Target;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;

use super::sizes::measure;
use super::summary::Summary;

const VERSION: &str = "0.1.10";

fn archive(path: &Path, payload: &[u8]) {
    let mut tar = tar::Builder::new(GzEncoder::new(File::create(path).unwrap(), Compression::fast()));
    let mut header = tar::Header::new_gnu();
    header.set_size(payload.len().try_into().unwrap());
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, "program", payload).unwrap();
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn each_distribution_counts_its_download_and_only_the_files_installed() {
    for target in Target::ALL {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        let plan = target.plan(VERSION);
        let feed = json!({"Assets": [
            {"Version":"0.1.9", "Type":"Full", "FileName":"old"},
            {"Version":VERSION, "Type":"Full", "FileName":"full"},
            {"Version":VERSION, "Type":"Delta", "FileName":"delta"}
        ]});
        fs::write(dir.join(&plan.desktop.feed), feed.to_string()).unwrap();
        fs::write(dir.join("full"), [0; 50]).unwrap();
        fs::write(dir.join("delta"), [0; 10]).unwrap();
        for download in plan.desktop.downloads {
            let path = dir.join(download.file);
            if path.extension().unwrap() == "zip" {
                let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
                for name in ["app", "worker", "__MACOSX/metadata"] {
                    zip.start_file(name, SimpleFileOptions::default()).unwrap();
                    zip.write_all(&[0; 500]).unwrap();
                }
                zip.add_symlink("sq.version", "resources/sq.version", SimpleFileOptions::default()).unwrap();
                zip.finish().unwrap();
            } else {
                fs::write(path, [0; 40]).unwrap();
            }
        }
        if let Some(hub) = plan.hub {
            archive(&dir.join(hub.archive.file), &[0; 2000]);
        }
        if let Some(worker) = plan.worker {
            archive(&dir.join(worker.file), &[0; 300]);
        }

        let sizes = measure(dir, target, VERSION, false).unwrap();

        let rows: Vec<_> = sizes.files.iter().map(|f| (f.kind.as_str(), f.installed_bytes)).collect();
        let mut expected = match target {
            Target::MacosArm64 => vec![("Portable", Some(1000))],
            Target::LinuxAmd64 | Target::LinuxArm64 => vec![("AppImage", Some(40))],
            Target::WinAmd64 | Target::WinArm64 => vec![("Setup", None), ("Portable", Some(1000))],
        };
        expected.extend([("Full update", None), ("Delta", None)]);
        if target.has_hub() {
            expected.push(("Hub", Some(2000)));
        }
        if target.worker_archive(VERSION).is_some() {
            expected.push(("Worker", Some(300)));
        }
        assert_eq!(rows, expected);
        assert_eq!(sizes.files.iter().find(|f| f.kind == "Delta").unwrap().download_bytes, 10);
        fs::remove_file(dir.join("full")).unwrap();
        assert!(measure(dir, target, VERSION, false).is_err());
    }
}

#[test]
fn a_provider_can_be_measured_without_an_app_or_a_feed() {
    let scratch = tempfile::tempdir().unwrap();
    let target = Target::LinuxAmd64;
    let file = scratch.path().join(&target.plan(VERSION).providers[0].archive.file);
    archive(&file, &[0; 800]);

    let sizes = measure(scratch.path(), target, VERSION, true).unwrap();

    assert_eq!(sizes.files[0].kind, "microsandbox");
    assert_eq!(sizes.files[0].download_bytes, fs::metadata(file).unwrap().len());
    assert_eq!(sizes.files[0].installed_bytes, Some(800));
}

fn report(needs: Value) -> Summary {
    Summary::collect(&serde_json::from_value(needs).unwrap()).unwrap()
}

#[test]
fn changes_compare_the_same_target_and_package_across_versions() {
    let sample = |target: &str, kind: &str, version: &str, mib: u64| {
        json!({"target":target,"version":version,"files":[{
            "kind":kind,"file":format!("{kind}-{version}"),
            "download_bytes":mib*1_048_576,"installed_bytes":(10-mib)*1_048_576
        }]})
        .to_string()
    };
    let make = |version: &str, mib| {
        report(json!({
            "linux-amd64":{"outputs":{"sizes":sample("linux-amd64","Worker",version,3)}},
            "linux-arm64":{"outputs":{"sizes":sample("linux-arm64","Worker",version,mib)}},
            "providers-linux-arm64":{"outputs":{
                "sizes":sample("linux-arm64","microsandbox",version,1),
                "state":"verified"
            }},
            "macos-arm64":{"outputs":{"sizes":""}}
        }))
    };
    let old = make("0.1.9", 2);
    let now = make(VERSION, 4);

    let text = now.markdown(Some(&old)).unwrap();

    assert!(text.contains("Changes from 0.1.9"));
    assert!(text.contains("linux-arm64 | Worker | 4.00 | +2.00 | 6.00 | −2.00"));
    assert!(text.contains("linux-arm64 | microsandbox | 1.00 | 0 | 9.00 | 0"));
    assert!(text.contains("| linux-arm64 | — | verified |"));
    for earlier in [None, Some(&now)] {
        assert!(old.markdown(earlier).unwrap().contains("No earlier release"));
    }
}

#[test]
fn target_results_survive_retries_and_skipped_packages() {
    let summary = report(json!({
        "build-linux-arm64":{"result":"cancelled"},
        "linux-arm64":{"result":"skipped","outputs":{"state":""}},
        "build-linux-amd64":{"result":"failure"},
        "linux-amd64":{"result":"skipped"},
        "macos-arm64":{"outputs":{"state":"reverified"}},
        "win-amd64":{"result":"failure"},
        "win-arm64":{"outputs":{"state":"packaged"}},
        "providers-linux-arm64":{"outputs":{"state":"verified"}},
        "providers-linux-amd64":{"outputs":{"state":"uploaded"}},
        "build-providers-macos-arm64":{"result":"failure"},
        "build-publisher":{"result":"success"}
    }));

    let text = summary.markdown(None).unwrap();

    assert!(text.contains("No packages measured"));
    assert!(text.contains("| linux-arm64 | cancelled | verified |"));
    assert!(text.contains("| linux-amd64 | failure | uploaded |"));
    assert!(text.contains("| macos-arm64 | reverified | failure |"));
    assert!(text.contains("| win-amd64 | failure | — |"));
    assert!(text.contains("| win-arm64 | packaged | — |"));
}

#[test]
fn a_target_cannot_report_another_architectures_package() {
    let sizes = json!({"target":"win-arm64","version":VERSION,"files":[]});
    let needs = json!({"win-amd64":{"outputs":{"sizes":sizes.to_string()}}});
    assert!(Summary::collect(&serde_json::from_value(needs).unwrap()).is_err());
}
