use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use process::testing::{Shipped, files_under};
use protocol::Build;
use protocol::paths::{DAEMON_NAME, DaemonFiles, Paths, worker_file};

use super::publish_copy;
use crate::Daemon;
use crate::tests::{
    VERSION, build, build_dir, daemon_script, files_in, install, names_of, paths_in, ship, ship_pair, stamped,
    wait_for, worker_script,
};

/// Reads its original from a pipe, so it can be caught halfway.
struct CopyFromPipe {
    pipe: File,
    copying: std::thread::JoinHandle<io::Result<PathBuf>>,
}

impl CopyFromPipe {
    /// Returns once `first` has been copied.
    fn start(dir: &Path, paths: &Paths, first: &[u8]) -> Self {
        let hub = install(dir, "pipe", &daemon_script(VERSION, "# the slower hub"));
        let original = hub.with_file_name(worker_file());
        std::fs::remove_file(&original).unwrap();
        assert!(Command::new("mkfifo").arg(&original).status().unwrap().success());
        let copying = std::thread::spawn({
            let (daemon, paths) = (stamped(&hub, 1), paths.clone());
            move || daemon.to_start(&paths)
        });
        // Without blocking, which fails until the copy is reading from the other end.
        let mut pipe = wait_for("the copy to open the original", || {
            OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&original).ok()
        });
        pipe.write_all(first).unwrap();
        let length = u64::try_from(first.len()).unwrap();
        wait_for("the first part to be copied", || {
            let mut entries = std::fs::read_dir(build_dir(paths)).ok()?.flatten();
            entries.any(|f| f.path().join(worker_file()).metadata().is_ok_and(|m| m.len() == length)).then_some(())
        });
        Self { pipe, copying }
    }

    fn finish(self, rest: &[u8]) -> io::Result<PathBuf> {
        let Self { mut pipe, copying } = self;
        pipe.write_all(rest).unwrap();
        drop(pipe);
        copying.join().unwrap()
    }
}

#[test]
fn a_hub_or_worker_from_another_build_prevents_publication() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        for (hub, worker) in [("next", VERSION), (VERSION, "next")] {
            let original = ship_pair(shipped, dir.path(), hub, &daemon_script(hub, ""), &worker_script(worker));

            let made = stamped(original.whole(), 1).to_start(&paths);

            assert!(made.is_err(), "{shipped:?}");
            assert_eq!(files_in(&build_dir(&paths)), Vec::<String>::new(), "{shipped:?}");
        }
    }
}

#[test]
fn a_copy_is_kept_once_made_even_when_the_original_changes() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let first = daemon_script(VERSION, "# the first build");
    let daemon = stamped(&install(dir.path(), "app", &first), 1);
    let copy = daemon.to_start(&paths).unwrap();
    let made = std::fs::metadata(&copy).unwrap().ino();

    install(dir.path(), "app", &daemon_script("the-next-build", "# an update"));
    let again = daemon.to_start(&paths).unwrap();

    assert_eq!(again, copy);
    assert_eq!(std::fs::metadata(&copy).unwrap().ino(), made, "made again");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), first);
}

#[test]
fn a_copy_only_appears_once_it_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let script = worker_script(VERSION);
    let copying = CopyFromPipe::start(dir.path(), &paths, &script.as_bytes()[..4]);

    let hub = paths.hub_copy(&build(1));
    let worker = hub.with_file_name(worker_file());
    let in_place_halfway = hub.exists() || worker.exists();
    let copy = copying.finish(&script.as_bytes()[4..]).unwrap();

    assert!(!in_place_halfway, "a half-written copy was in place");
    assert_eq!(copy, hub);
    assert_eq!(std::fs::read_to_string(worker).unwrap(), script);
}

#[test]
fn publication_can_resume_after_either_plain_program_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let script = daemon_script(VERSION, "");
    let daemon = stamped(&install(dir.path(), "app", &script), 1);
    let hub = daemon.to_start(&paths).unwrap();
    let worker = hub.with_file_name(worker_file());

    for (missing, expected) in [(&hub, script), (&worker, worker_script(VERSION))] {
        std::fs::remove_file(missing).unwrap();

        assert_eq!(daemon.to_start(&paths).unwrap(), hub);
        assert_eq!(std::fs::read_to_string(missing).unwrap(), expected);
    }
}

#[test]
fn a_copy_another_client_put_in_place_first_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let slower = format!("{}# the slower client's", worker_script(VERSION));
    let copying = CopyFromPipe::start(dir.path(), &paths, &slower.as_bytes()[..4]);
    let first = daemon_script(VERSION, "# the first client's");
    let copy = stamped(&install(dir.path(), "app", &first), 1).to_start(&paths).unwrap();
    let worker = DaemonFiles::at(&copy).worker();
    let published = std::fs::metadata(&copy).unwrap().ino();
    let published_worker = std::fs::metadata(&worker).unwrap().ino();

    let also = copying.finish(&slower.as_bytes()[4..]).unwrap();

    assert_eq!(also, copy);
    assert_eq!(std::fs::metadata(&copy).unwrap().ino(), published, "replaced");
    assert_eq!(std::fs::metadata(&worker).unwrap().ino(), published_worker, "worker replaced");
    assert_eq!(std::fs::read_to_string(worker).unwrap(), worker_script(VERSION));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), first);
    assert_eq!(files_in(&build_dir(&paths)), names_of(&DaemonFiles::at(&copy)), "a temporary file was left behind");
}

#[test]
fn clients_copying_at_once_each_get_a_whole_copy() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let script = daemon_script(VERSION, &"# padding\n".repeat(100_000));
        let original = ship(shipped, dir.path(), "app", &script);
        let daemon = stamped(original.whole(), 1);
        let copy = paths.hub_copy_of(&build(1), &original);
        let whole = (script, worker_script(VERSION), files_under(original.whole()));
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));

        let copies = Vec::from_fn(8, |_| {
            let (daemon, paths, barrier, copy) = (daemon.clone(), paths.clone(), barrier.clone(), copy.clone());
            std::thread::spawn(move || {
                barrier.wait();
                let program = daemon.to_start(&paths).unwrap();
                (
                    std::fs::read_to_string(program).unwrap(),
                    std::fs::read_to_string(copy.worker()).unwrap(),
                    files_under(copy.whole()),
                )
            })
        });

        for copied in copies {
            assert!(copied.join().unwrap() == whole, "{shipped:?}: a copy that wasn't whole");
        }
        assert_eq!(files_in(&build_dir(&paths)), names_of(&copy), "{shipped:?}: a temporary copy was left behind");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_quarantine_mark_on_the_original_does_not_follow_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let original = install(dir.path(), "app", &daemon_script(VERSION, ""));
    let xattr = |args: &[&str], file: &Path| Command::new("xattr").args(args).arg(file).output().unwrap();
    assert!(xattr(&["-w", "com.apple.quarantine", "0081;00000000;test;"], &original).status.success());

    let copy = stamped(&original, 1).to_start(&paths).unwrap();

    let mark = xattr(&["-p", "com.apple.quarantine"], &copy);
    assert!(!mark.status.success(), "{}", String::from_utf8_lossy(&mark.stdout));
}

#[test]
fn builds_with_the_same_version_and_another_number_get_different_copies() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let original = install(dir.path(), "app", &daemon_script(VERSION, ""));

    let one = stamped(&original, 1).to_start(&paths).unwrap();
    let two = stamped(&original, 2).to_start(&paths).unwrap();

    assert_ne!(one, two);
    assert_eq!(two, paths.hub_copy(&build(2)));
}

/// The slower client found no copy when it looked, and had its copy ready once the first client's copy was in place.
#[test]
fn a_bundle_another_client_put_in_place_first_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let first = daemon_script(VERSION, "# the first client's");
    let original = ship(Shipped::Bundle, dir.path(), "app", &first);
    let program = stamped(original.whole(), 1).to_start(&paths).unwrap();
    let published = std::fs::metadata(&program).unwrap().ino();
    let slower = ship(Shipped::Bundle, dir.path(), "slower", &daemon_script(VERSION, "# the slower client's"));
    let copy = paths.hub_copy_of(&build(1), &original);

    let also = publish_copy(&slower, &build(1), &copy);

    assert!(also.is_ok(), "{also:?}");
    assert_eq!(std::fs::metadata(&program).unwrap().ino(), published, "replaced");
    assert_eq!(std::fs::read_to_string(&program).unwrap(), first);
    assert_eq!(files_in(&build_dir(&paths)), names_of(&copy), "a temporary folder was left behind");
}

#[test]
fn the_daemon_beside_a_client_is_its_bundle_on_a_mac_and_the_plain_program_anywhere_else() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap();
    std::fs::write(app.join("roundhouse"), "").unwrap();
    let bundle = DaemonFiles::bundle_in(&app);

    let without = Daemon::beside(&app.join("roundhouse"), Build::UNSTAMPED).unwrap();
    std::fs::create_dir_all(bundle.program().parent().unwrap()).unwrap();
    std::fs::write(bundle.program(), "").unwrap();
    let with = Daemon::beside(&app.join("roundhouse"), Build::UNSTAMPED).unwrap();

    assert_eq!(without.path, app.join(DAEMON_NAME));
    assert_eq!(with.path, if cfg!(target_os = "macos") { bundle.whole() } else { without.path.as_path() });
}
