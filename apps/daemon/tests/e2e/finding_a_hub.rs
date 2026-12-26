#![cfg(test)]

use std::fs::File;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Stdio;

use protocol::StampedBuild;
use protocol::capability::settings::Settings;
use protocol::client::HubStart;
use protocol::model::{AgentKind, WorkspaceStatus};

use crate::support::{TestDaemon, commit_settings, terminate, wait_for_setup, wait_for_turn_end, wait_until};

/// The desktop app starts a hub from a background thread with every signal blocked, and that carries
/// across exec. Blocking `SIGCHLD` alone is enough to make the first `git` hang.
#[test]
fn a_hub_started_with_every_signal_blocked_still_works() {
    use std::os::unix::process::CommandExt as _;

    let mut daemon = TestDaemon::start();
    daemon.kill_hub();
    let mut command = daemon.command();
    // SAFETY: both are async-signal-safe, and `sigfillset` initializes the set.
    unsafe {
        command.pre_exec(|| {
            let mut all = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
            libc::sigfillset(all.as_mut_ptr());
            libc::pthread_sigmask(libc::SIG_SETMASK, all.as_ptr(), std::ptr::null_mut());
            Ok(())
        });
    }
    daemon.hub = Some(command.spawn().unwrap().into());
    wait_until("the hub to accept connections", || {
        local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test").is_ok()
    });
    let client = daemon.client();
    let repo = test_hub::add_checkout(&client, &daemon.repo());

    // On its own thread, because what this checks for is a hang.
    let (created, result) = std::sync::mpsc::channel();
    let creating = client.clone();
    std::thread::spawn(move || {
        let _ = created.send(test_hub::create_workspace(&creating, &repo.id));
    });
    let workspace = result.recv_timeout(waiting::LIMIT).expect("creating a workspace hung").unwrap();
    assert_eq!(workspace.status, WorkspaceStatus::Ready);

    let session = client.session_create(&workspace.id, AgentKind::Claude, Settings::default(), None).unwrap();
    client.session_prompt(&session.id, "tool:echo done > done.txt", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    assert!(PathBuf::from(workspace.path.unwrap()).join("done.txt").exists());
    drop(client);
    let mut hub = daemon.hub.take().unwrap();
    terminate(hub.id());
    wait_until("the hub to stop on SIGTERM", || !matches!(hub.try_wait(), Ok(None)));
}

/// Replacing a hub depends on this. If stopping returned before the old hub let go of its lock, a new one
/// could exit straight away, and nothing would start another.
#[test]
fn stopping_a_hub_returns_once_it_has_let_go_of_its_lock() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);

    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();

    // Not left to starting a new hub, as a client that gets there too soon waits out the old one anyway.
    let lock = std::fs::File::open(daemon.path("home").join("hub.lock")).unwrap();
    lock.try_lock().expect("the hub should have let go of its lock");
    daemon.hub.take().unwrap().wait().unwrap();
}

#[test]
fn a_client_can_start_a_new_hub_as_soon_as_stopping_the_last_one_returns() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);
    let first = daemon.hub_pid();

    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();

    let launcher = daemon.daemon_at(crate::support::daemon());
    let client = local_hub::connect_or_start(daemon.runtime(), &daemon.paths(), &launcher, "test").unwrap();
    let status = client.hub_status().unwrap();
    // First, because nothing else would stop this hub if an assertion failed.
    client.hub_shutdown().unwrap();
    daemon.hub.take().unwrap().wait().unwrap();
    assert_ne!(status.pid, first);
    assert!(status.on_demand, "a client started this one because it needed it");
}

/// The hub says so, and a client then leaves its restarts to the service.
#[test]
fn a_hub_its_service_manager_started_says_so() {
    let mut daemon = TestDaemon::start();
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    daemon.hub.take().unwrap().wait().unwrap();

    daemon.start_hub_with(&["--service"]);

    let status = local_hub::connect_running(daemon.runtime(), &daemon.paths(), "cli").unwrap().hub_status().unwrap();
    assert_eq!(status.start(), HubStart::AsService);
    assert!(!status.on_demand, "so a client doesn't restart it");
}

/// Only a hub of a service moves its log aside, since whoever starts any other opens its log.
#[test]
fn a_hub_of_a_service_moves_its_log_aside_once_its_long_and_goes_on_to_a_new_one() {
    const LONG: u64 = 11 * 1024 * 1024;
    let mut daemon = TestDaemon::start();
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    daemon.hub.take().unwrap().wait().unwrap();
    let log = daemon.paths().log;
    let aside = log.with_file_name("hub.log.1");
    let opened = || File::options().create(true).append(true).open(&log).unwrap();
    opened().set_len(LONG).unwrap();
    let mut command = daemon.command();
    command.arg("--service").stdout(opened()).stderr(opened());

    daemon.hub = Some(command.spawn().unwrap().into());

    wait_until("the hub to accept connections", || {
        local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test").is_ok()
    });
    assert_eq!(std::fs::metadata(&aside).unwrap().len(), LONG, "nothing more is written to the one moved aside");
    assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(std::fs::read_to_string(&log).unwrap().contains("hub.listening"), "its lines are in the new one");
}

/// As a Mac's launcher starts one, with nowhere for its output to go.
#[test]
fn a_hub_told_to_keep_its_own_log_writes_there_whatever_its_output_is() {
    let mut daemon = TestDaemon::start();
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    daemon.hub.take().unwrap().wait().unwrap();
    let log = daemon.paths().log;
    let _ = std::fs::remove_file(&log);
    let mut command = daemon.command();
    command.args(["--on-demand", "--own-log"]).stdout(Stdio::null()).stderr(Stdio::null());

    daemon.hub = Some(command.spawn().unwrap().into());

    wait_until("the hub to accept connections", || {
        local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test").is_ok()
    });
    assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(std::fs::read_to_string(&log).unwrap().contains("hub.listening"));
}

/// The service starts the hub again after it fails, and not after it succeeds, so a hub that leaves its workers for
/// the next one, as for an update, exits as a failure would, and one that's stopped doesn't.
#[test]
fn a_hub_that_restarts_exits_for_its_service_to_start_it_again_and_one_stopped_does_not() {
    let mut daemon = TestDaemon::start();
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    let stopped = daemon.hub.take().unwrap().wait().unwrap();
    daemon.start_hub_with(&["--service"]);

    client_core::restart_hub(&daemon.client()).unwrap();
    let restarted = daemon.hub.take().unwrap().wait().unwrap();

    assert!(stopped.success(), "{stopped}");
    assert_eq!(restarted.code(), Some(75), "EX_TEMPFAIL");
}

#[test]
fn a_hub_started_through_a_link_stays_on_its_version_when_the_link_moves() {
    use std::os::unix::fs::symlink;

    let mut daemon = TestDaemon::start();
    daemon.kill_hub();
    let (old, new, current) = (daemon.path("old"), daemon.path("new"), daemon.path("current"));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    daemon.env.remove(protocol::testing::ENV_TEST_WORKER);
    process::testing::Shipped::Program
        .install_pair(crate::support::daemon(), crate::support::test_worker(), &old)
        .unwrap();
    std::fs::write(daemon.path("broken"), "#!/bin/sh\nexit 1\n").unwrap();
    process::testing::Shipped::Program.install(&daemon.path("broken"), &new).unwrap();
    symlink(&old, &current).unwrap();
    daemon.hub = Some(daemon.command_at(&current.join("roundhoused")).spawn().unwrap().into());
    wait_until("the hub to accept connections", || {
        local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test").is_ok()
    });

    std::fs::remove_file(&current).unwrap();
    symlink(&new, &current).unwrap();

    // This is the first thing to need a worker, so it would start the broken one.
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:still here", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
}

/// An update replaces the app's files, its daemon among them, so a hub an installed build started runs from that
/// build's copy, and so does the next hub a client starts.
#[test]
fn a_stamped_build_runs_its_hub_from_a_copy_that_updating_the_app_leaves_alone() {
    let mut daemon = TestDaemon::start();
    daemon.kill_hub();
    let app = daemon.path("app");
    std::fs::create_dir_all(&app).unwrap();
    daemon.env.remove(protocol::testing::ENV_TEST_WORKER);
    process::testing::Shipped::Program
        .install_pair(crate::support::daemon(), crate::support::test_worker(), &app)
        .unwrap();
    let build = StampedBuild::new(protocol::this_build!().version(), 1).unwrap();
    let mut launcher = daemon.daemon_at(app.join("roundhoused"));
    launcher.build = Some(build);
    let copy = daemon.paths().hub_copy(&build);

    let started = local_hub::connect_or_start(daemon.runtime(), &daemon.paths(), &launcher, "test")
        .and_then(|client| client.hub_status().map_err(Into::into));
    let command = started.map(|status| command_line(status.pid));
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    let command = command.unwrap();
    assert!(command.starts_with(&format!("{} hub", copy.display())), "{command}");

    // The same file, started by the test daemon, so the test has the hub's process to wait for once it's stopped.
    daemon.hub = Some(daemon.command_at(&copy).spawn().unwrap().into());
    wait_until("the hub to accept connections", || {
        local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test").is_ok()
    });
    // The update, with a daemon that can run neither a hub nor a worker.
    std::fs::write(daemon.path("broken"), "#!/bin/sh\nexit 1\n").unwrap();
    process::testing::Shipped::Program.install(&daemon.path("broken"), &app).unwrap();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:still here", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);
    local_hub::stop_hub(daemon.runtime(), &daemon.paths()).unwrap();
    daemon.hub.take().unwrap().wait().unwrap();

    // The broken daemon never answers, so this only connects if it starts the copy again.
    let next = local_hub::connect_or_start(daemon.runtime(), &daemon.paths(), &launcher, "test")
        .and_then(|client| client.hub_status().map_err(Into::into));
    let _ = local_hub::stop_hub(daemon.runtime(), &daemon.paths());
    assert!(next.is_ok(), "{next:?}");
}

pub(crate) fn command_line(pid: u32) -> String {
    let output =
        std::process::Command::new("ps").args(["-ww", "-o", "args=", "-p", &pid.to_string()]).output().unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// The code in a workspace can be another build of Roundhouse, whose commands would otherwise reach this hub.
#[test]
fn setup_gets_only_the_declared_roundhouse_variables_and_agents_and_hooks_get_none() {
    let daemon = TestDaemon::start();
    commit_settings(&daemon, "[scripts]\nsetup = \"env > setup-env.txt\"\n");
    // Git runs this while the worker adds a worktree, and any command the worker runs can do the same.
    let hook = daemon.repo().join(".git/hooks/post-checkout");
    process::testing::write_program(&hook, "#!/bin/sh\nenv > hook-env.txt\n").unwrap();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    wait_for_setup(&client, &workspace.id);

    client.session_prompt(&session.id, "tool:env > agent-env.txt", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    let script_variables = [
        "ROUNDHOUSE_HUB_ID",
        "ROUNDHOUSE_HUB_NAME",
        "ROUNDHOUSE_PROJECT_ID",
        "ROUNDHOUSE_PROJECT_NAME",
        "ROUNDHOUSE_PROVIDER_ID",
        "ROUNDHOUSE_PROVIDER_NAME",
        "ROUNDHOUSE_PROVIDER_TYPE",
    ];
    let worktree = PathBuf::from(workspace.path.unwrap());
    for file in ["setup-env.txt", "agent-env.txt", "hook-env.txt"] {
        let env = std::fs::read_to_string(worktree.join(file)).unwrap();
        assert!(env.lines().any(|line| line.starts_with("PATH=")), "{file} isn't an environment: {env}");
        let mut names: Vec<_> = env
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, _)| name)
            .filter(|name| name.starts_with("ROUNDHOUSE_"))
            .collect();
        names.sort_unstable();
        let expected = if file == "setup-env.txt" { script_variables.as_slice() } else { &[] };
        assert_eq!(names, expected, "{file}");
    }
}

#[test]
fn a_hub_that_drops_the_connection_before_reading_it_is_replaced() {
    replaces_a_hub_that_drops_the_connection(false);
}

#[test]
fn a_hub_that_drops_the_connection_after_reading_it_is_replaced() {
    replaces_a_hub_that_drops_the_connection(true);
}

/// The client finds out differently depending on how far it got: a failed write, or no reply.
fn replaces_a_hub_that_drops_the_connection(reads_hello_first: bool) {
    let mut daemon = TestDaemon::start();
    daemon.kill_hub();
    let socket = daemon.path("dying.sock");
    let dying = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let door = local_hub::Door::holding_the_lock(&daemon.paths(), &socket).unwrap();
    let hub_going_away = std::thread::spawn(move || {
        let (connection, _) = dying.accept().unwrap();
        if reads_hello_first {
            let mut hello = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(&connection), &mut hello).unwrap();
        }
        // In this order, so the hub has gone before the client finds out and starts a real one.
        drop(door);
        drop(connection);
    });

    let launcher = daemon.daemon_at(crate::support::daemon());
    let client = local_hub::connect_or_start(daemon.runtime(), &daemon.paths(), &launcher, "test").unwrap();
    hub_going_away.join().unwrap();
    assert!(client.hub_status().is_ok());
    client.hub_shutdown().unwrap();
}

/// The app stops a hub it asked about only if that's still the hub there, since another may have started since.
#[test]
fn stopping_a_hub_by_its_pid_leaves_another_alone() {
    let mut daemon = TestDaemon::start();
    let pid = daemon.client().hub_status().unwrap().pid;

    local_hub::stop_hub_if_still(daemon.runtime(), &daemon.paths(), pid + 1).unwrap();

    assert_eq!(daemon.client().hub_status().unwrap().pid, pid);
    local_hub::stop_hub_if_still(daemon.runtime(), &daemon.paths(), pid).unwrap();
    assert!(daemon.hub.take().unwrap().wait().unwrap().success());
}
