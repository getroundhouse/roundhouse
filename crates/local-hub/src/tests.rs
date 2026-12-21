use std::fs::Permissions;
use std::io::Write as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::Component;

use client_core::stand_in_hub::{Does, StandIn};
use process::testing::{Shipped, files_under};
use protocol::paths::{DaemonFiles, daemon_version_line, worker_file, worker_version_line};

use super::*;

pub(super) const VERSION: &str = "abc123";

pub(super) fn daemon_script(version: &str, body: &str) -> String {
    let line = daemon_version_line(version);
    format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo \"{line}\"; exit; fi\n{body}\n")
}

pub(super) fn worker_script(version: &str) -> String {
    format!("#!/bin/sh\necho \"{}\"\n", worker_version_line(version))
}

pub(super) const SAYS_WHERE_IT_RAN: &str = "echo \"$0\" > \"$ROUNDHOUSE_HOME/started-from\"";

pub(super) fn paths_in(dir: &Path) -> Paths {
    protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.join("home").to_string_lossy().into_owned()),
        protocol::paths::ENV_WORKSPACES => Some(dir.join("workspaces").to_string_lossy().into_owned()),
        _ => None,
    })
    .unwrap()
}

/// Keys made for the tests, not the user's, set once for the process.
pub(super) fn use_test_keys() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        let keys = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        crate::use_client_keys(crate::ClientKeys::in_file_at(keys.path().join("cli.key")));
    });
}

/// Installs `script` as the daemon in a folder `name` of `dir`, through a rename, as an update replaces it.
pub(super) fn install(dir: &Path, name: &str, script: &str) -> PathBuf {
    let app = dir.join(name);
    std::fs::create_dir_all(&app).unwrap();
    for (program, script) in [(DAEMON_NAME, script), (worker_file().as_str(), &worker_script(VERSION))] {
        std::fs::write(app.join("new"), script).unwrap();
        std::fs::set_permissions(app.join("new"), Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(app.join("new"), app.join(program)).unwrap();
    }
    app.join(DAEMON_NAME)
}

/// The daemon `script`, shipped this way, in `dir`'s folder `app`.
pub(super) fn ship(shipped: Shipped, dir: &Path, app: &str, script: &str) -> DaemonFiles {
    ship_pair(shipped, dir, app, script, &worker_script(VERSION))
}

pub(super) fn ship_pair(shipped: Shipped, dir: &Path, app: &str, script: &str, worker: &str) -> DaemonFiles {
    let source = dir.join(format!("{app}-script"));
    let helper = dir.join(format!("{app}-worker"));
    std::fs::write(&helper, worker).unwrap();
    std::fs::write(&source, script).unwrap();
    shipped.install_pair(&source, &helper, &dir.join(app)).unwrap()
}

pub(super) fn build(number: u64) -> StampedBuild {
    StampedBuild::new(VERSION, number).unwrap()
}

/// Stands in for the daemon's role that starts a hub apart from its client, which a script lacks.
const STARTER: &str = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter");

/// The daemon at `path`, a script, whose hubs the stand-in starts.
pub(super) fn script_at(path: impl Into<PathBuf>) -> Daemon {
    Daemon::in_place(path).started_by(PathBuf::from(STARTER))
}

pub(super) fn stamped(original: &Path, number: u64) -> Daemon {
    Daemon { build: Some(build(number)), ..script_at(original) }
}

pub(super) fn build_dir(paths: &Paths) -> PathBuf {
    paths.hub_copy(&build(1)).parent().unwrap().to_path_buf()
}

pub(super) fn copy_name(paths: &Paths) -> String {
    paths.hub_copy(&build(1)).file_name().unwrap().to_string_lossy().into_owned()
}

pub(super) fn names_of(copy: &DaemonFiles) -> Vec<String> {
    let mut names = vec![copy.whole().file_name().unwrap().to_string_lossy().into_owned()];
    if let DaemonFiles::Program(_) = copy {
        names.push(worker_file());
    }
    names.sort();
    names
}

pub(super) fn files_in(dir: &Path) -> Vec<String> {
    let mut files: Vec<_> =
        std::fs::read_dir(dir).unwrap().map(|file| file.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    files
}

pub(super) fn wait_for<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    waiting::thread::until_ok(Duration::from_secs(10), || {
        found().ok_or_else(|| format!("timed out waiting for {what}"))
    })
}

pub(super) fn started_from(paths: &Paths) -> String {
    let file = paths.data_dir.join("started-from");
    wait_for("the daemon to run", || std::fs::read_to_string(&file).ok()?.strip_suffix('\n').map(str::to_string))
}

/// A bundle's copy is the whole bundle, since a Mac runs a bundle's program only with the rest of it as it was sealed.
#[test]
fn a_stamped_build_starts_its_hub_from_a_copy_kept_for_it() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let script = daemon_script(VERSION, SAYS_WHERE_IT_RAN);
        let original = ship(shipped, dir.path(), "app", &script);

        start_hub(&paths, &stamped(original.whole(), 1)).unwrap();

        let copy = paths.hub_copy_of(&build(1), &original);
        assert_eq!(started_from(&paths), copy.program().to_str().unwrap(), "{shipped:?}");
        assert_eq!(std::fs::read_to_string(copy.program()).unwrap(), script, "{shipped:?}");
        assert_eq!(std::fs::read_to_string(copy.worker()).unwrap(), worker_script(VERSION), "{shipped:?}");
        assert_eq!(files_under(copy.whole()), files_under(original.whole()), "{shipped:?}");
        assert_eq!(files_in(&build_dir(&paths)), names_of(&copy), "{shipped:?}: a temporary copy was left behind");
    }
}

#[test]
fn any_other_build_starts_the_daemon_where_it_is() {
    for shipped in Shipped::EACH {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        let original = ship(shipped, dir.path(), "app", &daemon_script(VERSION, SAYS_WHERE_IT_RAN));

        start_hub(&paths, &script_at(original.whole())).unwrap();

        assert_eq!(started_from(&paths), original.program().to_str().unwrap(), "{shipped:?}");
        assert!(!paths.daemons_dir.exists(), "{shipped:?}");
    }
}

/// Cargo sets `CARGO_MANIFEST_DIR` for a test, so it stands for this process's environment.
#[test]
fn a_daemon_in_an_environment_starts_its_hub_in_that_alone() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let says = "echo \"${ONLY-} ${CARGO_MANIFEST_DIR-none}\" > \"$ROUNDHOUSE_HOME/given\"";
    let original = install(dir.path(), "app", &daemon_script(VERSION, says));
    let vars = [("ONLY".as_ref(), "this".as_ref())];

    start_hub(&paths, &script_at(&original).in_environment(vars)).unwrap();

    let given = || std::fs::read_to_string(paths.data_dir.join("given")).ok().filter(|said| said.ends_with('\n'));
    assert_eq!(wait_for("the daemon to run", given), "this none\n");
}

/// Apart from this client, so closing its terminal doesn't reach the hub.
#[cfg(unix)]
#[test]
fn a_hub_leads_a_new_session() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let says = "echo $$ > \"$ROUNDHOUSE_HOME/pid\"; exec sleep 30";
    let original = install(dir.path(), "app", &daemon_script(VERSION, says));

    start_hub(&paths, &script_at(&original)).unwrap();

    let file = paths.data_dir.join("pid");
    let pid: libc::pid_t =
        wait_for("the daemon to say its PID", || std::fs::read_to_string(&file).ok()?.trim().parse().ok());
    // SAFETY: getsid and kill take any PID and touch no memory.
    let session = unsafe { libc::getsid(pid) };
    // SAFETY: as above.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    assert_eq!(session, pid, "the hub isn't the leader of a session");
}

#[cfg(unix)]
#[test]
fn the_data_directory_and_the_log_a_client_makes_are_only_its_users() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let original = install(dir.path(), "app", &daemon_script(VERSION, "exit 0"));

    start_hub(&paths, &script_at(&original)).unwrap();

    assert_eq!(std::fs::metadata(&paths.data_dir).unwrap().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(&paths.log).unwrap().mode() & 0o777, 0o600);
}

#[test]
fn a_hub_runs_in_its_data_directory_and_is_handed_whole_paths() {
    // Under /tmp, since the socket's path, with a `..` for each directory of the checkout, has a length limit.
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    // The same directory, named from the one this test runs in.
    let up: PathBuf = std::env::current_dir().unwrap().components().skip(1).map(|_| Component::ParentDir).collect();
    let relative = up.join(dir.path().strip_prefix("/").unwrap());
    let paths = paths_in(&relative);
    let says = "{ pwd -P; echo \"$0\"; echo \"$ROUNDHOUSE_HOME\"; echo \"$ROUNDHOUSE_WORKSPACES\"; } > \"$ROUNDHOUSE_HOME/ran\"";
    install(dir.path(), "app", &daemon_script(VERSION, says));

    start_hub(&paths, &script_at(relative.join("app").join(DAEMON_NAME))).unwrap();

    let file = paths.data_dir.join("ran");
    let ran =
        wait_for("the daemon to run", || std::fs::read_to_string(&file).ok().filter(|ran| ran.lines().count() == 4));
    let [ran_in, program, home, workspaces] = ran.lines().map(Path::new).collect::<Vec<_>>()[..] else {
        panic!("{ran}")
    };
    assert_eq!(ran_in, paths.data_dir.canonicalize().unwrap());
    assert!([program, home, workspaces].iter().all(|path| path.is_absolute()), "{ran}");
    assert_eq!(home.canonicalize().unwrap(), ran_in);
}

#[test]
fn a_build_whose_copy_cannot_be_made_is_not_started_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let original = install(dir.path(), "app", &daemon_script(VERSION, SAYS_WHERE_IT_RAN));
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    std::fs::write(&paths.daemons_dir, "not a directory").unwrap();

    let started = start_hub(&paths, &stamped(&original, 1));

    assert!(started.is_err());
    assert!(!paths.data_dir.join("started-from").exists(), "it started the original instead");
}

#[test]
fn a_client_that_cannot_start_its_hub_joins_one_started_meanwhile() {
    use_test_keys();
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    let original = dir.path().join("pipe");
    std::fs::write(dir.path().join(worker_file()), worker_script(VERSION)).unwrap();
    assert!(Command::new("mkfifo").arg(&original).status().unwrap().success());
    let connecting = std::thread::spawn({
        let (daemon, paths) = (stamped(&original, 1), paths.clone());
        move || {
            let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
            connect_or_start(runtime.handle(), &paths, &daemon, "test").map(drop)
        }
    });
    // It's copying, so it found no hub. Then another is up, and this copy doesn't turn out to be the build.
    let mut pipe = wait_for("the copy to open the original", || {
        OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&original).ok()
    });
    let stand_in = dir.path().join("stand-in.sock");
    StandIn::default().as_companion().listen(&stand_in, |_| Does::Nothing);
    let _door = Door::holding_the_lock(&paths, &stand_in).unwrap();
    pipe.write_all(daemon_script("another build", "").as_bytes()).unwrap();
    drop(pipe);

    let joined = connecting.join().unwrap();

    assert!(joined.is_ok(), "{joined:?}");
}

#[test]
fn the_daemon_a_client_finds_is_the_one_beside_it() {
    let beside = Daemon::find(build(3).into()).unwrap();

    let this_binary = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert_eq!(beside.path, this_binary.with_file_name(DAEMON_NAME));
    assert_eq!(beside.build, Some(build(3)));
}

#[test]
fn the_daemon_beside_a_linked_binary_is_in_the_version_the_link_named() {
    let dir = tempfile::tempdir().unwrap();
    let version = dir.path().canonicalize().unwrap().join("abc123");
    std::fs::create_dir(&version).unwrap();
    std::fs::write(version.join("roundhouse"), "").unwrap();
    std::os::unix::fs::symlink(&version, dir.path().join("current")).unwrap();

    let daemon = Daemon::beside(&dir.path().join("current/roundhouse"), Build::UNSTAMPED).unwrap();

    assert_eq!(daemon.path, version.join(DAEMON_NAME));
}
