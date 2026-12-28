#![cfg(test)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use process::testing::Shipped;
use protocol::StampedBuild;
use protocol::paths::{DaemonFiles, Paths};

#[cfg(target_os = "macos")]
use crate::finding_a_hub::command_line;
use crate::support::TestDaemon;
#[cfg(target_os = "macos")]
use crate::support::wait_for_turn_end;
use crate::worker_launching::Local;

/// Every update leaves a copy behind, so a client that starts a hub removes those nothing runs from, once they're old
/// enough. A worker that outlived the hub of its build runs from that build's copy, which stays.
#[test]
fn starting_a_hub_removes_the_copies_nothing_runs_from_but_not_a_worker_s() {
    let mut daemon = TestDaemon::prepared();
    daemon.env.remove(protocol::testing::ENV_TEST_WORKER);
    // The version this daemon gives, which a copy is checked against.
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = daemon.paths();
    // Build 1 has a worker running from it; builds 2 and 3 never run, so empty files stand in for their copies.
    let shipped = install(&daemon.path("app"), Shipped::Program);
    let active = paths.hub_copy_of(&build(1), &shipped);
    std::fs::create_dir_all(active.whole().parent().unwrap()).unwrap();
    process::testing::install_program(crate::support::daemon(), active.whole()).unwrap();
    process::testing::install_program(crate::support::test_worker(), &active.worker()).unwrap();
    set_age(active.whole(), 48);
    set_age(&active.worker(), 48);
    for (number, ago) in [(2, 48), (3, 1)] {
        let copy = paths.hub_copy(&build(number));
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        File::create(&copy).unwrap();
        set_age(&copy, ago);
    }
    let worker = daemon.runtime().block_on(worker_from(active.worker()));
    let mut launcher = daemon.daemon_at(shipped.whole());
    launcher.build = Some(build(4));

    let hub = StartedHub(paths.clone(), daemon.runtime().clone());
    let started = local_hub::connect_or_start(daemon.runtime(), &paths, &launcher, "test");
    drop(hub);
    // The old worker still needs its executable each time Git asks for credentials.
    let state_dir = worker.in_instance("");
    let helper = daemon.env.command(active.worker()).arg("git-credential").arg(state_dir).arg("erase").output();
    drop(worker);

    started.unwrap();
    assert!(helper.unwrap().status.success());
    let left: Vec<_> = (1..=4).map(|number| paths.hub_copy(&build(number)).exists()).collect();
    assert_eq!(left, [true, false, true, true], "the copies of builds 1 to 4");
}

/// So macOS knows the hub, and the workers it starts, by the bundle.
#[cfg(target_os = "macos")]
#[test]
fn a_build_that_ships_a_bundle_runs_its_hub_and_its_workers_from_its_copy_of_the_bundle() {
    let mut daemon = TestDaemon::prepared();
    daemon.env.remove(protocol::testing::ENV_TEST_WORKER);
    let shipped = install(&daemon.path("app"), Shipped::Bundle);
    // The version this daemon gives, which its copy is checked against.
    let build = StampedBuild::new(protocol::this_build!().version(), 1).unwrap();
    let mut launcher = daemon.daemon_at(shipped.whole());
    launcher.build = Some(build);
    let copy = daemon.paths().hub_copy_of(&build, &shipped);

    let _hub = StartedHub(daemon.paths(), daemon.runtime().clone());
    let client = local_hub::connect_or_start(daemon.runtime(), &daemon.paths(), &launcher, "test").unwrap();
    let hub = command_line(client.hub_status().unwrap().pid);
    assert!(hub.starts_with(&format!("{} hub", copy.program().display())), "{hub}");

    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:from a bundle", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let worker = command_line(daemon.worker_pid());
    // A hub names the program its workers run from with every link in its path followed.
    let program = std::fs::canonicalize(copy.worker()).unwrap();
    assert!(worker.starts_with(&format!("{} worker", program.display())), "{worker}");
}

#[cfg(target_os = "macos")]
#[test]
fn starting_a_hub_removes_the_bundles_nothing_runs_from_but_not_a_worker_s() {
    let mut daemon = TestDaemon::prepared();
    daemon.env.remove(protocol::testing::ENV_TEST_WORKER);
    let shipped = install(&daemon.path("app"), Shipped::Bundle);
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = daemon.paths();
    let copy = |number| paths.hub_copy_of(&build(number), &shipped);
    // Build 1 has a worker running from it; builds 2 and 3 never run, so empty bundles stand in for their copies.
    let active = copy(1);
    install(active.whole().parent().unwrap(), Shipped::Bundle);
    set_age(&active.program(), 48);
    for (number, ago) in [(2, 48), (3, 1)] {
        let unused = copy(number);
        std::fs::create_dir_all(unused.program().parent().unwrap()).unwrap();
        File::create(unused.program()).unwrap();
        File::create(unused.whole().join("Contents").join("Info.plist")).unwrap();
        set_age(&unused.program(), ago);
    }
    let worker = daemon.runtime().block_on(worker_from(active.worker()));
    let mut launcher = daemon.daemon_at(shipped.whole());
    launcher.build = Some(build(4));

    let hub = StartedHub(paths.clone(), daemon.runtime().clone());
    let started = local_hub::connect_or_start(daemon.runtime(), &paths, &launcher, "test");
    drop(hub);
    // The old worker still needs its executable each time Git asks for credentials.
    let state_dir = worker.in_instance("");
    let helper = daemon.env.command(active.worker()).arg("git-credential").arg(state_dir).arg("erase").output();
    drop(worker);

    started.unwrap();
    assert!(helper.unwrap().status.success());
    let left: Vec<_> = (1..=4).map(|number| copy(number).whole().exists()).collect();
    assert_eq!(left, [true, false, true, true], "the bundles of builds 1 to 4");
    assert!(!copy(2).whole().parent().unwrap().exists(), "build 2's directory was left with nothing in it");
}

/// A worker that has claimed its instance and dials a hub that never answers, as one whose hub has gone does.
async fn worker_from(program: PathBuf) -> Local {
    let worker = Local::new(|_| program).await;
    worker.start().await.unwrap();
    worker.claimed().await;
    worker
}

/// Stops a detached hub `connect_or_start` started, even if an assertion fails.
struct StartedHub(Paths, tokio::runtime::Handle);

impl Drop for StartedHub {
    fn drop(&mut self) {
        let _ = local_hub::stop_hub(&self.1, &self.0);
    }
}

fn set_age(path: &Path, hours_ago: u64) {
    let made = SystemTime::now() - Duration::from_hours(hours_ago);
    File::options().write(true).open(path).unwrap().set_modified(made).unwrap();
}

fn install(dir: &Path, shipped: Shipped) -> DaemonFiles {
    shipped.install_pair(crate::support::daemon(), crate::support::test_worker(), dir).unwrap()
}
