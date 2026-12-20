use std::fs::File;

use process::RunningFrom;
use protocol::paths::{DaemonFiles, daemon_file, worker_file};

use super::super::tests::{build, copy_name, files_in, paths_in};
use super::*;

/// Longer ago than a copy is kept.
const LONG_AGO: Duration = Duration::from_hours(48);

fn copies(paths: &Paths, numbers: &[u64], ago: Duration) {
    for &number in numbers {
        let copy = DaemonFiles::Program(paths.hub_copy(&build(number)));
        copy_at(&copy.program(), ago);
        copy_at(&copy.worker(), ago);
    }
}

fn copy_at(copy: &Path, ago: Duration) {
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    File::create(copy).unwrap().set_modified(SystemTime::now() - ago).unwrap();
}

fn left(paths: &Paths) -> Vec<String> {
    files_in(&paths.daemons_dir)
}

/// A newer build's recent copy stays, as any recent copy does.
#[test]
fn every_copy_goes_once_a_day_old_but_this_builds() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[1, 2, 4], LONG_AGO);
    copies(&paths, &[3], Duration::from_hours(1));

    remove_unused(&paths, &build(2));

    assert_eq!(left(&paths), ["abc123-2", "abc123-3"]);
}

#[test]
fn a_copy_a_process_runs_from_stays() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[1, 2, 3], LONG_AGO);
    let _running = RunningFrom::mark(&paths.hub_copy(&build(1))).unwrap();

    remove_unused(&paths, &build(3));

    assert_eq!(left(&paths), ["abc123-1", "abc123-3"]);
    assert!(paths.hub_copy(&build(1)).with_file_name(worker_file()).exists());
}

/// Older builds named their copies for the daemon, not Roundhouse Hub.
#[test]
fn a_copy_named_for_the_daemon_goes_unless_a_process_runs_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[3], LONG_AGO);
    let named_for_the_daemon = |number| paths.hub_copy(&build(number)).with_file_name(daemon_file());
    for number in [1, 2] {
        copy_at(&named_for_the_daemon(number), LONG_AGO);
    }
    let _running = RunningFrom::mark(&named_for_the_daemon(1)).unwrap();

    remove_unused(&paths, &build(3));

    assert_eq!(left(&paths), ["abc123-1", "abc123-3"]);
    assert_eq!(files_in(named_for_the_daemon(1).parent().unwrap()), [daemon_file()]);
}

/// A bundle is one thing, so it stays or goes with everything in it.
#[test]
fn a_bundle_goes_whole_unless_a_process_runs_from_the_program_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[3], LONG_AGO);
    let bundle = |number| paths.hub_copy_of(&build(number), &DaemonFiles::bundle_in(Path::new("app")));
    for number in [1, 2] {
        copy_at(&bundle(number).program(), LONG_AGO);
        copy_at(&bundle(number).worker(), LONG_AGO);
        File::create(bundle(number).whole().join("Contents").join("Info.plist")).unwrap();
    }
    let _running = RunningFrom::mark(&bundle(1).program()).unwrap();

    remove_unused(&paths, &build(3));

    assert_eq!(left(&paths), ["abc123-1", "abc123-3"]);
    assert_eq!(files_in(&bundle(1).whole().join("Contents")), ["Helpers", "Info.plist", "MacOS"]);
    assert!(bundle(1).program().exists());
    assert!(bundle(1).worker().exists());
}

#[test]
fn a_temporary_copy_goes_once_abandoned_and_one_being_made_stays() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[1], LONG_AGO);
    let build_dir = paths.hub_copy(&build(1)).parent().unwrap().to_path_buf();
    let [abandoned_file, file_being_made, abandoned_folder, folder_being_made] =
        [10, 20, 30, 40].map(|number| format!("{}{number}.0", temporary_prefix()));
    for file in [&abandoned_file, &file_being_made] {
        File::create(build_dir.join(file)).unwrap();
    }
    for folder in [&abandoned_folder, &folder_being_made] {
        std::fs::create_dir(build_dir.join(folder)).unwrap();
        File::create(build_dir.join(folder).join("part of a bundle")).unwrap();
    }
    let long_unchanged = SystemTime::now() - ABANDONED_AFTER - Duration::from_secs(1);
    for abandoned in [&abandoned_file, &abandoned_folder] {
        File::open(build_dir.join(abandoned)).unwrap().set_modified(long_unchanged).unwrap();
    }

    remove_unused(&paths, &build(1));

    assert_eq!(files_in(&build_dir), [file_being_made, folder_being_made, copy_name(&paths), worker_file()]);
}

#[test]
fn a_directory_with_no_copy_goes_unless_one_is_being_made_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[3], LONG_AGO);
    for number in [1, 2] {
        std::fs::create_dir_all(paths.hub_copy(&build(number)).parent().unwrap()).unwrap();
    }
    let making = paths.hub_copy(&build(2)).with_file_name(format!("{}10.0", temporary_prefix()));
    File::create(making).unwrap();

    remove_unused(&paths, &build(3));

    assert_eq!(left(&paths), ["abc123-2", "abc123-3"]);
}

#[test]
fn what_is_not_a_builds_directory_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    copies(&paths, &[1, 2], LONG_AGO);
    for other in ["notes", "abc123-07"] {
        std::fs::create_dir_all(paths.daemons_dir.join(other)).unwrap();
    }
    std::fs::write(paths.daemons_dir.join("abc123-9"), "a file, not a directory").unwrap();

    remove_unused(&paths, &build(2));

    assert_eq!(left(&paths), ["abc123-07", "abc123-2", "abc123-9", "notes"]);
}
