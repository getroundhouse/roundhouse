use std::cell::Cell;
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

use process::testing::Shipped;
use protocol::paths::{DIR_NAME, DaemonFiles, ENV_HOME, HOME_VAR, LauncherFiles, resolve};

use super::asking::once_started;
use crate::Daemon;

/// launchd does nothing the first time, as while the launcher of the hub before is still running.
#[test]
fn a_hub_is_asked_for_again_until_one_has_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("hub.lock");
    let held = File::create(&lock).unwrap();
    let asked = Cell::new(0);

    once_started(&lock, waiting::LIMIT, || {
        asked.set(asked.get() + 1);
        if asked.get() == 2 { held.try_lock().map_err(io::Error::from) } else { Ok(()) }
    })
    .unwrap();

    assert_eq!(asked.get(), 2);
}

#[test]
fn asking_fails_at_once_where_launchd_refuses_and_in_time_where_no_hub_starts() {
    let lock = Path::new("no-lock-here");

    let refused = once_started(lock, waiting::LIMIT, || Err(io::ErrorKind::NotFound.into())).unwrap_err();
    let none = once_started(lock, Duration::ZERO, || Ok(())).unwrap_err();

    assert_eq!(refused.kind(), io::ErrorKind::NotFound);
    assert_eq!(none.kind(), io::ErrorKind::TimedOut);
}

/// A checkout ships none, and one run with its data elsewhere, as Cargo runs it, isn't what the job starts.
#[test]
fn only_a_mac_s_hub_that_ships_a_launcher_and_is_given_nothing_starts_through_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("program");
    std::fs::write(&source, "").unwrap();
    let bundle = Shipped::Bundle.install(&source, dir.path()).unwrap();
    let through = |given: Option<&str>| {
        let env = |name: &str| (Some(name) == given).then(|| "given".into());
        Daemon::in_place(bundle.whole()).through_its_launcher(env).through_launcher
    };
    assert!(!through(None), "it ships none");

    let launcher = bundle.launcher().unwrap().program();
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    std::fs::write(&launcher, "").unwrap();

    assert_eq!(through(None), cfg!(target_os = "macos"));
    assert!(!through(Some(ENV_HOME)));
}

/// The property list can't be made for each Mac, so it's compared with what a client starts a hub from. Without the
/// `ProcessType`, launchd slows the hub and everything it starts, as `docs/reference/launchd.md` says.
#[cfg(unix)]
#[test]
fn the_app_s_property_list_starts_the_hub_through_the_link_a_client_points_at_it() {
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/package");
    let job = plist::Value::from_file(shipped.join("HubLauncher.LaunchAgent.plist")).unwrap();
    let job = job.as_dictionary().unwrap();
    let text = |key: &str| job.get(key).and_then(plist::Value::as_string).unwrap();
    let asked: Vec<_> = job.get("ProgramArguments").and_then(plist::Value::as_array).unwrap().iter().collect();
    let asked: Vec<_> = asked.into_iter().map(|argument| argument.as_string().unwrap()).collect();

    assert_eq!(text("ProcessType"), "Interactive");
    let launcher = LauncherFiles::in_dir(Path::new("Contents/Library/LoginItems"));
    assert_eq!(Path::new(text("BundleProgram")), launcher.program());
    let bundle = plist::Value::from_file(shipped.join("HubLauncher.Info.plist")).unwrap();
    let name = bundle.as_dictionary().and_then(|info| info.get("CFBundleDisplayName")).unwrap();
    assert_eq!(
        name.as_string().map(OsStr::new),
        launcher.whole().file_stem(),
        "macOS shows one that differs as its file"
    );
    #[cfg(target_os = "macos")]
    assert_eq!(text("Label"), super::mac::LABEL);
    let paths = resolve(|name| (name == HOME_VAR).then(|| "/home".to_owned())).unwrap();
    let hub = DaemonFiles::bundle_in(&paths.launched_hub_copy()).program();
    let hub = hub.strip_prefix("/home").unwrap().to_str().unwrap().replace(DIR_NAME, "roundhouse");
    if cfg!(target_os = "macos") {
        assert_eq!(asked[1..], [hub.as_str(), "hub", "--on-demand", "--own-log"]);
    }
}
