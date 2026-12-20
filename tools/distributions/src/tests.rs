use super::*;

const VERSION: &str = "0.1.42";

fn paths(contents: &Contents) -> Vec<&str> {
    contents.programs.iter().map(|program| program.path.as_str()).collect()
}

#[test]
fn every_target_has_a_distinct_feed_and_builds_for_the_machine_that_will_run_it() {
    let targets = [
        ("macos-arm64", "aarch64-apple-darwin", "osx-arm64", Some("releases.osx.json")),
        ("linux-amd64", "x86_64-unknown-linux-gnu", "linux-x64", None),
        ("linux-arm64", "aarch64-unknown-linux-gnu", "linux-arm64", None),
        ("win-amd64", "x86_64-pc-windows-msvc", "win-x64", Some("releases.win.json")),
        ("win-arm64", "aarch64-pc-windows-msvc", "win-arm64", None),
    ];
    assert_eq!(Target::ALL.len(), targets.len());
    for (name, triple, runtime, older) in targets {
        let plan = Target::named(name).unwrap().plan(VERSION);
        assert_eq!(plan.rust_target, triple);
        assert_eq!(plan.desktop.runtime, runtime);
        if let Some(worker) = plan.worker {
            assert_eq!(update_feed::hub_channel_for(triple), Some(name));
            assert_eq!(worker.contents.single_program().unwrap().built_name, "roundhouse-worker");
        } else {
            assert_eq!(update_feed::hub_channel_for(triple), None);
        }
        assert_eq!(plan.desktop.feed, format!("releases.{name}.json"));
        assert_eq!(plan.desktop.older_feed.as_deref(), older);
        assert_eq!(plan.desktop.smoke, Smoke::VersionsAndHubLifecycle);
    }
    for other in ["win", "osx", "linux-x64", "stable", "canary", VERSION] {
        assert_eq!(Target::named(other), None);
    }
}

#[test]
fn mac_ships_the_same_nested_programs_in_the_app_and_the_signed_hub_archive() {
    let plan = Target::MacosArm64.plan(VERSION);
    let hub = plan.hub.unwrap();
    assert_eq!(plan.desktop.signing, Signing::SignAndNotarizeApp);
    assert_eq!(hub.archive.signing, Signing::ExtractSignedHub);
    assert_eq!(hub.download, "Roundhouse-macos-arm64-hub.tar.gz");
    let local = [
        "Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub",
        "Roundhouse Hub.app/Contents/Helpers/Roundhouse Worker",
        "roundhouse",
    ];
    assert_eq!(paths(&hub.archive.contents), local);
    assert_eq!(paths(&plan.desktop.contents)[1..], local);
    assert!(plan.desktop.contents.resources.contains(&"libroundhouse_now_playing.dylib"));
    assert!(plan.worker.is_none());
    assert_eq!(plan.providers[0].archive.signing, Signing::SignAndNotarizeProvider);
}

#[test]
fn windows_ships_all_four_programs_together_and_no_standalone_archives() {
    for (target, dependency) in [(Target::WinAmd64, "vcredist143-x64"), (Target::WinArm64, "vcredist143-arm64")] {
        let plan = target.plan(VERSION);
        assert_eq!(
            paths(&plan.desktop.contents),
            ["roundhouse-desktop.exe", "roundhoused.exe", "roundhouse-worker.exe", "roundhouse.exe",]
        );
        for program in &plan.desktop.contents.programs {
            assert_eq!(program.built_name, format!("{}.exe", program.binary));
        }
        assert_eq!(plan.desktop.runtime_dependency, Some(dependency));
        assert!(plan.desktop.contents.resources.contains(&"onnxruntime.dll"));
        assert_eq!(plan.desktop.signing, Signing::MetadataOnly);
        assert!(plan.hub.is_none() && plan.worker.is_none() && plan.providers.is_empty());
    }
}

#[test]
fn linux_ships_the_same_worker_alone_and_with_the_hub_under_one_signed_record() {
    for target in [Target::LinuxArm64, Target::LinuxAmd64] {
        let plan = target.plan(VERSION);
        let hub = plan.hub.unwrap().archive;
        let worker = plan.worker.unwrap();
        assert_eq!(paths(&hub.contents), ["roundhoused", "roundhouse-worker", "roundhouse"]);
        assert_eq!(paths(&worker.contents), ["roundhoused"]);
        assert!(worker.contents.resources.is_empty());
        let program = &worker.contents.programs[0];
        assert_eq!(program.package, "worker-app");
        assert_eq!(program.binary, "roundhouse-worker");
        assert_eq!(hub.contents.programs[1].binary, program.binary);
        assert_eq!(worker.smoke, Smoke::WorkerStdioAndHelpers);
        assert_eq!(worker.signed_record, hub.signed_record);
        assert_eq!(worker.file, format!("Roundhouse-{VERSION}-{}-worker.tar.gz", target.name()));
        assert!(plan.desktop.contents.resources.contains(&"libonnxruntime.so"));
    }
}

#[test]
fn the_provider_version_can_advance_independently_of_the_app() {
    for target in [Target::MacosArm64, Target::LinuxAmd64, Target::LinuxArm64] {
        let plan = target.plan(VERSION);
        let [provider] = plan.providers.as_slice() else { panic!("expected one provider") };
        let name = target.name();
        assert_eq!(provider.name, "microsandbox");
        assert_eq!(paths(&provider.archive.contents), ["roundhouse-microsandbox"]);
        assert_eq!(provider.archive.smoke, Smoke::DescribeProvider);
        assert_eq!(provider.archive.signed_record, format!("providers.{name}.json"));
        assert_eq!(provider.archive.file, format!("Roundhouse-{VERSION}-{name}-provider-microsandbox.tar.gz"));
        assert_eq!(
            provider_archive(name, "0.1.43", "cloud"),
            format!("Roundhouse-0.1.43-{name}-provider-cloud.tar.gz")
        );
    }
}
