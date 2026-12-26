use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, Introduction, Result, hub_is_missing};
use protocol::paths::Paths;
use tokio::runtime::Handle;

use crate::daemon::start_hub;
use crate::dialed::hub_runs;
use crate::service::Manager;
use crate::{Daemon, old_copies};

const STARTING: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("no hub is running")]
    NoneStarted,
    #[error("the hub is installed as a service, and it's stopped. Start it with \"{}\"", .0.start_command())]
    ServiceStopped(Manager),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starting {
    IfNoneRuns,
    /// Starts none, as the app does once someone has stopped its hub, until they start it again.
    Never,
}

pub fn connect_or_start(
    runtime: &Handle,
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
) -> std::result::Result<Connection, ConnectError> {
    connect(runtime, paths, daemon, introduction, Starting::IfNoneRuns)
}

/// A hub that's running is connected to whatever `starting` says, and none is started where a service is installed to
/// run this data directory's hub.
pub fn connect(
    runtime: &Handle,
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
    starting: Starting,
) -> std::result::Result<Connection, ConnectError> {
    connect_with_start(runtime, paths, daemon, introduction, starting, || {})
}

/// Reports when this caller starts a hub, after checking for an existing hub and a service.
pub fn connect_with_start(
    runtime: &Handle,
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
    starting: Starting,
    on_start: impl FnOnce(),
) -> std::result::Result<Connection, ConnectError> {
    connect_inner(runtime, paths, daemon, introduction.into(), starting, on_start, || {})
}

fn connect_inner(
    runtime: &Handle,
    paths: &Paths,
    daemon: &Daemon,
    introduction: Introduction,
    starting: Starting,
    on_start: impl FnOnce(),
    on_wait: impl FnMut(),
) -> std::result::Result<Connection, ConnectError> {
    match crate::connect_local(runtime, paths, introduction.clone()) {
        Ok(client) => return Ok(client),
        Err(e) if hub_is_missing(&e) => {}
        Err(e) => return Err(e.into()),
    }
    if let Some(manager) = daemon.service_for(&paths.data_dir).map_err(ClientError::from)? {
        return Err(ConnectError::ServiceStopped(manager));
    }
    if starting == Starting::Never {
        return Err(ConnectError::NoneStarted);
    }
    if let Some(client) = wait_while_locked(runtime, paths, &introduction, on_wait)? {
        return Ok(client);
    }
    on_start();
    if let Err(couldnt) = start_hub(paths, daemon) {
        // Another client may have started one meanwhile, and removed the copy this one was about to start.
        return crate::connect_local(runtime, paths, introduction)
            .map_err(|e| if e.is_version_mismatch() { e } else { ClientError::from(couldnt) }.into());
    }
    let client = once_listening(STARTING, || crate::connect_local(runtime, paths, introduction.clone()))?;
    // A copy goes out of use once its hub has gone, which is when a client starts the next hub.
    if let Some(build) = &daemon.build {
        old_copies::remove_unused(paths, build);
        #[cfg(windows)]
        crate::fixed::remove_leftovers(paths);
    }
    Ok(client)
}

/// `None` once the hub holding the lock lets go of it, so the caller starts the next hub without racing the stopping
/// one for its lock.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace connecting polls while another hub holds the lock before listening or exiting"
)]
fn wait_while_locked(
    runtime: &Handle,
    paths: &Paths,
    introduction: &Introduction,
    mut on_wait: impl FnMut(),
) -> std::result::Result<Option<Connection>, ConnectError> {
    if !hub_runs(&paths.lock) {
        return Ok(None);
    }
    let deadline = Instant::now() + STARTING;
    loop {
        on_wait();
        std::thread::sleep(Duration::from_millis(25));
        match crate::connect_local(runtime, paths, introduction.clone()) {
            Ok(client) => return Ok(Some(client)),
            Err(e) if !hub_is_missing(&e) => return Err(e.into()),
            Err(e) => {
                if !hub_runs(&paths.lock) {
                    return Ok(None);
                }
                if Instant::now() >= deadline {
                    return Err(e.into());
                }
            }
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace connecting looks again at while the hub just started begins to listen"
)]
pub(crate) fn once_listening<T>(for_up_to: Duration, mut connect: impl FnMut() -> Result<T>) -> Result<T> {
    let deadline = Instant::now() + for_up_to;
    loop {
        match connect() {
            Ok(connected) => return Ok(connected),
            Err(e) if hub_is_missing(&e) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::service::launchd::launch_daemon;
    use crate::service::{Definition, Service};

    fn launch_daemon_at(path: &Path, data_dir: &Path) -> Definition {
        let service = Service {
            user: "ada".to_owned(),
            program: data_dir.join("service/current/roundhoused"),
            launcher: None,
            working_dir: data_dir.to_path_buf(),
            log: data_dir.join("hub.log"),
            environment: vec![(protocol::paths::ENV_HOME, data_dir.to_string_lossy().into_owned())],
        };
        std::fs::write(path, launch_daemon(&service)).unwrap();
        Definition { manager: Manager::Launchd, path: path.to_path_buf() }
    }

    /// A service installed for another data directory, such as another user's, leaves it to start one.
    #[test]
    fn a_client_starts_no_hub_where_a_service_is_installed_to_run_it() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here"));
        let definition = dir.path().join("dev.getroundhouse.hub.plist");

        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        let ours = daemon.clone().with_service_defined_at(launch_daemon_at(&definition, &paths.data_dir));
        ours.start_if_needed(&paths).unwrap();
        let mut starting = false;
        let refused =
            connect_with_start(runtime.handle(), &paths, &ours, "test", Starting::IfNoneRuns, || starting = true)
                .map(drop);
        assert!(!starting, "joining a service never reports starting a hub");

        assert!(matches!(refused, Err(ConnectError::ServiceStopped(Manager::Launchd))), "{refused:?}");
        assert!(!paths.data_dir.exists(), "it made nothing to start a hub in");
        let theirs = daemon.with_service_defined_at(launch_daemon_at(&definition, &dir.path().join("another")));
        let tried =
            connect_with_start(runtime.handle(), &paths, &theirs, "test", Starting::IfNoneRuns, || starting = true)
                .map(drop);
        assert!(starting, "reports starting before the daemon answers");
        assert!(matches!(tried, Err(ConnectError::Client(_))), "{tried:?}");
        assert!(paths.data_dir.exists(), "it made the data directory to start a hub in");
    }

    #[test]
    fn a_client_told_to_start_none_starts_none() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here"));

        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        let refused = connect(runtime.handle(), &paths, &daemon, "test", Starting::Never).map(drop);
        assert!(matches!(refused, Err(ConnectError::NoneStarted)), "{refused:?}");
        assert!(!paths.data_dir.exists(), "it made nothing to start a hub in");

        let definition = dir.path().join("dev.getroundhouse.hub.plist");
        let service = daemon.with_service_defined_at(launch_daemon_at(&definition, &paths.data_dir));
        let refused = connect(runtime.handle(), &paths, &service, "test", Starting::Never).map(drop);
        assert!(matches!(refused, Err(ConnectError::ServiceStopped(Manager::Launchd))), "{refused:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_running_hub_on_six_is_incompatible_even_when_installed_as_a_service() {
        use client_core::stand_in_hub::{Does, StandIn};

        crate::tests::use_test_keys();
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let lock = std::fs::File::create(&paths.lock).unwrap();
        lock.try_lock().unwrap();
        let socket = dir.path().join("stand-in.sock");
        let requests = StandIn::default().listen(&socket, |_| Does::Nothing);
        let _door = crate::Door::control_only(&paths, &socket).unwrap();
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here")).in_environment(std::iter::empty());
        let definition = dir.path().join("dev.getroundhouse.hub.plist");
        let service = daemon.clone().with_service_defined_at(launch_daemon_at(&definition, &paths.data_dir));

        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        for launcher in [&daemon, &service] {
            let result = connect_or_start(runtime.handle(), &paths, launcher, "test").map(drop);
            assert!(matches!(result, Err(ConnectError::Client(e)) if e.is_version_mismatch()));
        }
        let refused = crate::stop_hub(runtime.handle(), &paths).unwrap_err();
        assert!(refused.is_version_mismatch(), "{refused:?}");
        assert!(!hub_is_missing(&refused));
        assert!(crate::is_running(&paths));
        assert!(!paths.log.exists(), "a replacement was attempted");
        assert!(requests.is_empty(), "an application call reached the raw control stream");

        crate::open_local(runtime.handle(), &paths).unwrap().hello("raw".into()).unwrap();
        assert!(matches!(requests.try_recv().unwrap(), protocol::client::ClientRequest::Hello(_)));
    }

    #[test]
    fn a_client_joins_a_starting_hub_holding_the_lock_without_starting_another() {
        use std::sync::mpsc;

        use client_core::stand_in_hub::{Does, StandIn};

        crate::tests::use_test_keys();
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let lock = std::fs::File::create(&paths.lock).unwrap();
        lock.try_lock().unwrap();
        let (waiting_tx, waiting_rx) = mpsc::channel();
        // Starting a hub here would fail.
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here")).in_environment(std::iter::empty());
        let connecting = std::thread::spawn({
            let paths = paths.clone();
            move || {
                let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
                connect_inner(
                    runtime.handle(),
                    &paths,
                    &daemon,
                    "test".into(),
                    Starting::IfNoneRuns,
                    || {},
                    || {
                        let _ = waiting_tx.send(());
                    },
                )
                .map(drop)
            }
        });

        // Two polls confirm `wait_while_locked` saw the held lock, polled once, and kept waiting.
        waiting_rx.recv_timeout(waiting::LIMIT).expect("connect to enter wait_while_locked");
        waiting_rx.recv_timeout(waiting::LIMIT).expect("connect to keep waiting while lock is held");
        let stand_in = dir.path().join("stand-in.sock");
        StandIn::default().as_companion().listen(&stand_in, |_| Does::Nothing);
        let _hub = (lock, crate::Door::open(&paths, &stand_in).unwrap());

        let joined = connecting.join().unwrap();
        assert!(joined.is_ok(), "{joined:?}");
    }

    #[test]
    fn a_client_waits_for_a_stopping_hub_to_let_go_of_its_lock_before_starting_another() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, mpsc};

        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let lock = std::fs::File::create(&paths.lock).unwrap();
        lock.try_lock().unwrap();
        let released = Arc::new(AtomicBool::new(false));
        let started_while_locked = Arc::new(AtomicBool::new(false));
        let (waiting_tx, waiting_rx) = mpsc::channel();
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here")).in_environment(std::iter::empty());
        let connecting = std::thread::spawn({
            let (paths, released, started_while_locked) =
                (paths.clone(), released.clone(), started_while_locked.clone());
            move || {
                let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
                connect_inner(
                    runtime.handle(),
                    &paths,
                    &daemon,
                    "test".into(),
                    Starting::IfNoneRuns,
                    || {
                        if !released.load(Ordering::SeqCst) {
                            started_while_locked.store(true, Ordering::SeqCst);
                        }
                    },
                    || {
                        let _ = waiting_tx.send(());
                    },
                )
                .map(drop)
            }
        });

        waiting_rx.recv_timeout(waiting::LIMIT).expect("connect to enter wait_while_locked");
        waiting_rx.recv_timeout(waiting::LIMIT).expect("connect to keep waiting while lock is held");
        assert!(!started_while_locked.load(Ordering::SeqCst), "started while lock was still held");
        released.store(true, Ordering::SeqCst);
        drop(lock);

        let tried = connecting.join().unwrap();
        assert!(
            !started_while_locked.load(Ordering::SeqCst),
            "tried to start a new hub while the old one still held its lock"
        );
        assert!(matches!(tried, Err(ConnectError::Client(_))), "{tried:?}");
    }
}
