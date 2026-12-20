#![cfg(test)]

use std::fs::File;
use std::path::Path;
use std::time::{Duration, SystemTime};

use protocol::StampedBuild;
#[cfg(target_os = "macos")]
use protocol::paths::DaemonFiles;
use protocol::paths::Paths;

#[cfg(target_os = "macos")]
use crate::finding_a_hub::command_line;
#[cfg(target_os = "macos")]
use crate::support::wait_for_turn_end;
use crate::support::{TestDaemon, wait_until};

/// Every update leaves a copy behind, so a client that starts a hub removes those nothing runs from, once they're old
/// enough. A worker that outlived the hub of its build runs from that build's copy, which stays.
#[test]
fn starting_a_hub_removes_the_copies_nothing_runs_from_but_not_a_worker_s() {
    let daemon = TestDaemon::prepared();
    // The version this daemon gives, which a copy is checked against.
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = daemon.paths();
    // Build 1 has a worker running from it; builds 2 and 3 never run, so empty files stand in for their copies.
    let active = paths.hub_copy(&build(1));
    std::fs::create_dir_all(active.parent().unwrap()).unwrap();
    process::testing::install_program(crate::support::daemon(), &active).unwrap();
    set_age(&active, 48);
    for (number, ago) in [(2, 48), (3, 1)] {
        let copy = paths.hub_copy(&build(number));
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        File::create(&copy).unwrap();
        set_age(&copy, ago);
    }
    let state_dir = daemon.path("old-worker");
    let worker = crate::attaching::start_listening(&active, &daemon.path("workspaces"), &state_dir);
    let mut launcher = daemon.daemon_at(crate::support::daemon());
    launcher.build = Some(build(4));

    let hub = StartedHub(paths.clone());
    let started = local_hub::connect_or_start(&paths, &launcher, "test");
    drop(hub);
    process::signal_group(worker.pid, process::Signal::Kill);
    wait_until("the worker to go", || !worker.is_running());

    started.unwrap();
    let left: Vec<_> = (1..=4).map(|number| paths.hub_copy(&build(number)).exists()).collect();
    assert_eq!(left, [true, false, true, true], "the copies of builds 1 to 4");
}

/// So macOS knows the hub, and the workers it starts, by the bundle.
#[cfg(target_os = "macos")]
#[test]
fn a_build_that_ships_a_bundle_runs_its_hub_and_its_workers_from_its_copy_of_the_bundle() {
    let daemon = TestDaemon::prepared();
    let shipped = shipped_in_a_bundle(&daemon);
    // The version this daemon gives, which its copy is checked against.
    let build = StampedBuild::new(protocol::this_build!().version(), 1).unwrap();
    let mut launcher = daemon.daemon_at(shipped.whole());
    launcher.build = Some(build);
    let copy = daemon.paths().hub_copy_of(&build, &shipped).program();

    let _hub = StartedHub(daemon.paths());
    let client = local_hub::connect_or_start(&daemon.paths(), &launcher, "test").unwrap();
    let hub = command_line(client.hub_status().unwrap().pid);
    assert!(hub.starts_with(&format!("{} hub", copy.display())), "{hub}");

    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:from a bundle", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let worker = command_line(daemon.worker_pid());
    // A hub names the program its workers run from with every link in its path followed.
    let program = std::fs::canonicalize(&copy).unwrap();
    assert!(worker.starts_with(&format!("{} worker", program.display())), "{worker}");
}

#[cfg(target_os = "macos")]
#[test]
fn starting_a_hub_removes_the_bundles_nothing_runs_from_but_not_a_worker_s() {
    let daemon = TestDaemon::prepared();
    let shipped = shipped_in_a_bundle(&daemon);
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = daemon.paths();
    let copy = |number| paths.hub_copy_of(&build(number), &shipped);
    // Build 1 has a worker running from it; builds 2 and 3 never run, so empty bundles stand in for their copies.
    let active = copy(1);
    process::testing::install_bundle(crate::support::daemon(), active.whole(), &active.program()).unwrap();
    set_age(&active.program(), 48);
    for (number, ago) in [(2, 48), (3, 1)] {
        let unused = copy(number);
        std::fs::create_dir_all(unused.program().parent().unwrap()).unwrap();
        File::create(unused.program()).unwrap();
        File::create(unused.whole().join("Contents").join("Info.plist")).unwrap();
        set_age(&unused.program(), ago);
    }
    let state_dir = daemon.path("old-worker");
    let worker = crate::attaching::start_listening(&active.program(), &daemon.path("workspaces"), &state_dir);
    let mut launcher = daemon.daemon_at(shipped.whole());
    launcher.build = Some(build(4));

    let hub = StartedHub(paths.clone());
    let started = local_hub::connect_or_start(&paths, &launcher, "test");
    drop(hub);
    process::signal_group(worker.pid, process::Signal::Kill);
    wait_until("the worker to go", || !worker.is_running());

    started.unwrap();
    let left: Vec<_> = (1..=4).map(|number| copy(number).whole().exists()).collect();
    assert_eq!(left, [true, false, true, true], "the bundles of builds 1 to 4");
    assert!(!copy(2).whole().parent().unwrap().exists(), "build 2's directory was left with nothing in it");
}

/// Stops a detached hub `connect_or_start` started, even if an assertion fails.
struct StartedHub(Paths);

impl Drop for StartedHub {
    fn drop(&mut self) {
        let _ = local_hub::stop_hub(&self.0);
    }
}

fn set_age(path: &Path, hours_ago: u64) {
    let made = SystemTime::now() - Duration::from_hours(hours_ago);
    File::options().write(true).open(path).unwrap().set_modified(made).unwrap();
}

/// Sealed, so macOS runs its program from there and from a copy.
#[cfg(target_os = "macos")]
fn shipped_in_a_bundle(daemon: &TestDaemon) -> DaemonFiles {
    let shipped = DaemonFiles::bundle_in(&daemon.path("app"));
    process::testing::install_bundle(crate::support::daemon(), shipped.whole(), &shipped.program()).unwrap();
    shipped
}
