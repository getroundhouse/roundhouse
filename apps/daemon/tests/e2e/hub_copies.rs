#![cfg(test)]

use std::fs::File;
use std::time::{Duration, SystemTime};

use protocol::StampedBuild;
#[cfg(target_os = "macos")]
use protocol::paths::DaemonFiles;

#[cfg(target_os = "macos")]
use crate::finding_a_hub::command_line;
#[cfg(target_os = "macos")]
use crate::support::wait_for_turn_end;
use crate::support::{Stack, wait_until};

/// Every update leaves a copy behind, so a client that starts a hub removes those nothing runs from, once they're old
/// enough. A worker that outlived the hub of its build runs from that build's copy, which stays.
#[test]
fn starting_a_hub_removes_the_copies_nothing_runs_from_but_not_a_worker_s() {
    let mut stack = Stack::start();
    stack.kill_hub();
    let app = stack.path("app");
    std::fs::create_dir_all(&app).unwrap();
    process::testing::install_program(crate::support::daemon(), &app.join("roundhoused")).unwrap();
    // The version this daemon gives, which a copy is checked against.
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = stack.paths();
    // Builds 1 and 2 made their copies two days ago, and 3 an hour ago, and a worker of build 1 has outlived its hub.
    for (number, ago) in [(1, 48), (2, 48), (3, 1)] {
        let copy = paths.hub_copy(&build(number));
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        process::testing::install_program(crate::support::daemon(), &copy).unwrap();
        let made = SystemTime::now() - Duration::from_hours(ago);
        File::options().write(true).open(&copy).unwrap().set_modified(made).unwrap();
    }
    let state_dir = stack.path("old-worker");
    let worker = crate::attaching::start_listening(&paths.hub_copy(&build(1)), &stack.path("workspaces"), &state_dir);
    let mut daemon = stack.daemon(app.join("roundhoused"));
    daemon.build = Some(build(4));

    let started = local_hub::connect_or_start(&paths, &daemon, "test");
    let _ = local_hub::stop_hub(&stack.paths());
    process::signal_group(worker.pid, process::Signal::Kill);
    wait_until("the worker to go", || !worker.is_running());

    started.unwrap();
    let left: Vec<_> = (1..=4).map(|number| paths.hub_copy(&build(number)).exists()).collect();
    assert_eq!(left, [true, false, true, true], "the copies of builds 1 to 4");
}

/// Sealed, so macOS runs its program from there and from a copy.
#[cfg(target_os = "macos")]
fn shipped_in_a_bundle(stack: &Stack) -> DaemonFiles {
    let shipped = DaemonFiles::bundle_in(&stack.path("app"));
    process::testing::install_bundle(crate::support::daemon(), shipped.whole(), &shipped.program()).unwrap();
    shipped
}

/// So macOS knows the hub, and the workers it starts, by the bundle.
#[cfg(target_os = "macos")]
#[test]
fn a_build_that_ships_a_bundle_runs_its_hub_and_its_workers_from_its_copy_of_the_bundle() {
    let mut stack = Stack::start();
    stack.kill_hub();
    let shipped = shipped_in_a_bundle(&stack);
    // The version this daemon gives, which its copy is checked against.
    let build = StampedBuild::new(protocol::this_build!().version(), 1).unwrap();
    let mut daemon = stack.daemon(shipped.whole());
    daemon.build = Some(build);
    let copy = stack.paths().hub_copy_of(&build, &shipped).program();

    let started = local_hub::connect_or_start(&stack.paths(), &daemon, "test")
        .and_then(|client| client.hub_status().map_err(Into::into));
    let hub = started.map(|status| command_line(status.pid));
    // Before the assertion, because nothing else would stop this hub if it failed.
    local_hub::stop_hub(&stack.paths()).unwrap();
    let hub = hub.unwrap();
    assert!(hub.starts_with(&format!("{} hub", copy.display())), "{hub}");

    // The same program, started by the stack, so the stack stops it and the worker it starts.
    stack.hub = Some(stack.command_at(&copy).spawn().unwrap().into());
    wait_until("the hub to accept connections", || local_hub::connect_local(&stack.paths(), "test").is_ok());
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    client.session_prompt(&session.id, "say:from a bundle", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let worker = command_line(stack.worker_pid());
    // A hub names the program its workers run from with every link in its path followed.
    let program = std::fs::canonicalize(&copy).unwrap();
    assert!(worker.starts_with(&format!("{} worker", program.display())), "{worker}");
}

#[cfg(target_os = "macos")]
#[test]
fn starting_a_hub_removes_the_bundles_nothing_runs_from_but_not_a_worker_s() {
    let mut stack = Stack::start();
    stack.kill_hub();
    let shipped = shipped_in_a_bundle(&stack);
    let build = |number| StampedBuild::new(protocol::this_build!().version(), number).unwrap();
    let paths = stack.paths();
    let copy = |number| paths.hub_copy_of(&build(number), &shipped);
    // Builds 1 and 2 made their copies two days ago, and 3 an hour ago, and a worker of build 1 has outlived its hub.
    for (number, ago) in [(1, 48), (2, 48), (3, 1)] {
        let copy = copy(number);
        process::testing::install_bundle(crate::support::daemon(), copy.whole(), &copy.program()).unwrap();
        let made = SystemTime::now() - Duration::from_hours(ago);
        File::options().write(true).open(copy.program()).unwrap().set_modified(made).unwrap();
    }
    let state_dir = stack.path("old-worker");
    let worker = crate::attaching::start_listening(&copy(1).program(), &stack.path("workspaces"), &state_dir);
    let mut daemon = stack.daemon(shipped.whole());
    daemon.build = Some(build(4));

    let started = local_hub::connect_or_start(&paths, &daemon, "test");
    let _ = local_hub::stop_hub(&stack.paths());
    process::signal_group(worker.pid, process::Signal::Kill);
    wait_until("the worker to go", || !worker.is_running());

    started.unwrap();
    let left: Vec<_> = (1..=4).map(|number| copy(number).whole().exists()).collect();
    assert_eq!(left, [true, false, true, true], "the bundles of builds 1 to 4");
    assert!(!copy(2).whole().parent().unwrap().exists(), "build 2's directory was left with nothing in it");
}
