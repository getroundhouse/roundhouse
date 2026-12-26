use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use distributions::Target;

use super::desktop;
use super::packaging::check_stamp;

#[test]
fn a_dirty_stamp_does_not_match_a_clean_release() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("program");
    fs::write(&file, b"\xff0.1.42-dirty-20261220221155\0").unwrap();
    assert!(check_stamp(&file, "0.1.42").is_err());
    check_stamp(&file, "0.1.42-dirty-20261220221155").unwrap();
    fs::write(&file, b"\xff0.1.42\0").unwrap();
    check_stamp(&file, "0.1.42").unwrap();
}

/// Running workers lose the local network when it changes, so a new one is a decision, not a rebuild.
#[test]
fn the_launcher_kept_here_is_the_one_every_release_ships() {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("../package/hub-launcher");
    super::mac::check_launcher(&kept).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let rebuilt = dir.path().join("rebuilt");
    fs::write(&rebuilt, b"another build").unwrap();
    assert!(super::mac::check_launcher(&rebuilt).is_err());
}

#[test]
fn stage_the_runtime_with_its_notices_and_the_eigen_sources_beside_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let bins = dir.path().join("bins");
    fs::create_dir(&bins).unwrap();
    let notices = Path::new(env!("CARGO_MANIFEST_DIR")).join("../package/onnxruntime");
    let stage = || desktop::stage_onnx(dir.path(), &bins, "onnxruntime.dll", &notices);
    for name in ["LICENSE", "ThirdPartyNotices.txt"] {
        fs::write(dir.path().join(name), name).unwrap();
    }
    assert!(stage().is_err());
    assert_eq!(fs::read_dir(&bins).unwrap().count(), 0);
    fs::write(dir.path().join("onnxruntime.dll"), b"library").unwrap();
    stage().unwrap();
    let held: BTreeSet<_> = fs::read_dir(&bins).unwrap().map(|e| e.unwrap().path()).collect();
    let mut expected = BTreeSet::from([bins.join("onnxruntime.dll")]);
    for (name, staged) in
        [("LICENSE", "onnxruntime-LICENSE.txt"), ("ThirdPartyNotices.txt", "onnxruntime-ThirdPartyNotices.txt")]
    {
        let path = bins.join(staged);
        assert_eq!(fs::read_to_string(&path).unwrap(), name);
        expected.insert(path);
    }
    for entry in fs::read_dir(notices).unwrap() {
        let entry = entry.unwrap();
        let path = bins.join(entry.file_name());
        assert_eq!(fs::read(&path).unwrap(), fs::read(entry.path()).unwrap());
        expected.insert(path);
    }
    assert_eq!(held, expected);
}

#[test]
fn a_missing_program_or_a_resource_outside_the_program_directory_stops_packaging() {
    for target in [Target::WinAmd64, Target::WinArm64, Target::LinuxArm64, Target::LinuxAmd64] {
        let contents = target.plan("0.1.42").desktop.contents;
        let paths: Vec<_> = contents
            .programs
            .iter()
            .map(|p| p.path.as_str())
            .chain(contents.resources.iter().copied())
            .map(|name| format!("bin/{name}"))
            .collect();
        let held = paths.join("\n");
        desktop::check_contents(&contents, "bin", &held).unwrap();
        for file in paths {
            let misplaced = held.replace(&file, &format!("elsewhere/{file}"));
            let err = desktop::check_contents(&contents, "bin", &misplaced).unwrap_err();
            assert!(err.to_string().contains(&file), "{err}");
        }
    }
}

#[cfg(unix)]
#[test]
fn linux_archives_install_only_the_planned_programs_and_rename_the_sandbox_worker() {
    use process::testing::WholeEnvironment;

    use super::archive;
    for target in [Target::LinuxAmd64, Target::LinuxArm64] {
        let plan = target.plan("0.1.42");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let env = WholeEnvironment::for_a_test(root);
        let bins = root.join("bins");
        fs::create_dir(&bins).unwrap();
        for program in &plan.desktop.contents.programs {
            let file = bins.join(program.binary);
            fs::write(&file, program.binary).unwrap();
            archive::executable(&file).unwrap();
        }
        super::linux_archives(&plan, &bins, root).unwrap();
        let hub = plan.hub.unwrap().archive;
        let worker = plan.worker.unwrap();
        let provider = &plan.providers[0].archive;
        let program = bins.join("roundhouse-microsandbox");
        fs::write(&program, "roundhouse-microsandbox").unwrap();
        archive::single(provider, &program, root).unwrap();

        for item in [&hub, &worker, provider] {
            let into = root.join(format!("{}.unpacked", item.file));
            fs::create_dir(&into).unwrap();
            let unpacked =
                env.command("tar").arg("-xzf").arg(root.join(&item.file)).arg("-C").arg(&into).output().unwrap();
            assert!(unpacked.status.success(), "{unpacked:?}");
            let held: BTreeSet<_> = fs::read_dir(&into).unwrap().map(|e| e.unwrap().path()).collect();
            let planned = item.contents.programs.iter().map(|p| into.join(&p.path)).collect();
            assert_eq!(held, planned);
            for program in &item.contents.programs {
                assert_eq!(fs::read_to_string(into.join(&program.path)).unwrap(), program.binary);
            }
        }
        assert_eq!(
            fs::read_to_string(root.join(format!("{}.unpacked/roundhoused", worker.file))).unwrap(),
            "roundhouse-worker"
        );
    }
}
