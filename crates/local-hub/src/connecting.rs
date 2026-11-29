//! Connecting to this machine's hub, and starting one when none is running, unless a service is installed to run it.

use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, Introduction, Result, hub_is_missing};
use protocol::paths::Paths;

use crate::Daemon;
use crate::daemon::start_hub;
use crate::old_copies;
use crate::service::Manager;

/// How long a hub a client started has to begin listening.
const STARTING: Duration = Duration::from_secs(10);

/// Why [`connect`] didn't connect.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error(transparent)]
    Client(#[from] ClientError),
    /// No hub is running, and [`Starting::Never`] said to start none.
    #[error("no hub is running")]
    NoneStarted,
    /// No hub is running, and a service is installed to run this data directory's, which a client never starts a hub
    /// in place of. Only a person has it started again, with [`Manager::start`] or the command it says.
    #[error("the hub is installed as a service, and it's stopped. Start it with \"{}\"", .0.start_command())]
    ServiceStopped(Manager),
}

/// Whether [`connect`] may start a hub when none is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starting {
    /// Starts one, as a client does whenever it needs its hub, unless a service is installed to run it.
    IfNoneRuns,
    /// Starts none, as the app does once someone has stopped its hub, until they start it again. One that's running is
    /// connected to, whoever started it.
    Never,
}

/// Connects, starting a hub first if none is running, as [`connect`] does with [`Starting::IfNoneRuns`].
pub fn connect_or_start(
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
) -> std::result::Result<Connection, ConnectError> {
    connect(paths, daemon, introduction, Starting::IfNoneRuns)
}

/// Connects to this machine's hub, and starts one first if none is running, unless `starting` says to start none, or a
/// service is installed to run this data directory's hub. Then the hub is one someone manages themselves, which a
/// client never starts in the service's place, so it stays stopped until someone starts the service. Whichever holds a
/// client back, one that's running is connected to. The hub is a separate process that outlives this client, which is
/// why closing a client doesn't stop its agents. Once a hub this started is up, it removes the copies of the daemon in
/// the data directory that nothing runs from anymore.
pub fn connect(
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
    starting: Starting,
) -> std::result::Result<Connection, ConnectError> {
    let introduction = introduction.into();
    match Connection::connect(&paths.socket, introduction.clone()) {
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
    if let Err(couldnt) = start_hub(paths, daemon) {
        // Another client may have started one meanwhile, and removed the copy this one was about to start.
        return Connection::connect(&paths.socket, introduction).map_err(|_| ClientError::from(couldnt).into());
    }
    let client = once_listening(STARTING, || Connection::connect(&paths.socket, introduction.clone()))?;
    // A client starts a hub once the one before has gone, as for an update, which is when a copy goes out of use.
    if let Some(build) = &daemon.build {
        old_copies::remove_unused(paths, build);
        #[cfg(windows)]
        crate::fixed::remove_leftovers(paths);
    }
    Ok(client)
}

/// What `connect` makes once a hub just started begins to listen, trying again while it hasn't, for up to `for_up_to`.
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
    use super::*;
    use crate::service::launchd::launch_daemon;
    use crate::service::{Definition, Service};
    use std::path::Path;

    /// A launch daemon for the hub of `data_dir`, as `roundhouse hub install` writes one, at `path`.
    fn launch_daemon_at(path: &Path, data_dir: &Path) -> Definition {
        let service = Service {
            user: "ada".to_owned(),
            program: data_dir.join("service/current/roundhoused"),
            working_dir: data_dir.to_path_buf(),
            log: data_dir.join("hub.log"),
            environment: vec![(protocol::paths::ENV_HOME, data_dir.to_string_lossy().into_owned())],
        };
        std::fs::write(path, launch_daemon(&service)).unwrap();
        Definition { manager: Manager::Launchd, path: path.to_path_buf() }
    }

    /// With no hub running and a service installed for the data directory, a client starts no hub, and says the
    /// service is stopped. One installed for another data directory, another user's, leaves it to start one, which
    /// fails here, since there's no daemon.
    #[test]
    fn a_client_starts_no_hub_where_a_service_is_installed_to_run_it() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here"));
        let definition = dir.path().join("dev.getroundhouse.hub.plist");

        let ours = daemon.clone().with_service_defined_at(launch_daemon_at(&definition, &paths.data_dir));
        let refused = connect_or_start(&paths, &ours, "test").map(drop);

        assert!(matches!(refused, Err(ConnectError::ServiceStopped(Manager::Launchd))), "{refused:?}");
        assert!(!paths.data_dir.exists(), "it made nothing to start a hub in");
        let theirs = daemon.with_service_defined_at(launch_daemon_at(&definition, &dir.path().join("another")));
        let tried = connect_or_start(&paths, &theirs, "test").map(drop);
        assert!(matches!(tried, Err(ConnectError::Client(_))), "{tried:?}");
        assert!(paths.data_dir.exists(), "it made the data directory to start a hub in");
    }

    /// Told to start none, a client with no hub running starts none, and says so, or says a service is stopped where
    /// one is installed for the data directory, which says how to start it.
    #[test]
    fn a_client_told_to_start_none_starts_none() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        let daemon = Daemon::in_place(dir.path().join("no-daemon-here"));

        let refused = connect(&paths, &daemon, "test", Starting::Never).map(drop);
        assert!(matches!(refused, Err(ConnectError::NoneStarted)), "{refused:?}");
        assert!(!paths.data_dir.exists(), "it made nothing to start a hub in");

        let definition = dir.path().join("dev.getroundhouse.hub.plist");
        let service = daemon.with_service_defined_at(launch_daemon_at(&definition, &paths.data_dir));
        let refused = connect(&paths, &service, "test", Starting::Never).map(drop);
        assert!(matches!(refused, Err(ConnectError::ServiceStopped(Manager::Launchd))), "{refused:?}");
    }
}
