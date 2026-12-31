//! Reaching the hub on this machine over iroh, as `docs/decisions/clients-dial-the-hub.md` says. It's apart from
//! `client-core`, which a phone uses too, since only a client on the hub's machine dials it by a key kept in a file.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, ControlConnection, Introduction, Transport};
use client_dial::block_on;
use client_endpoint::{ClientEndpoint, DialError, Offer};
use connection_iroh::Connection as Dialed;
use hub_endpoint::client_list;
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};
use tokio::runtime::Handle;

/// The endpoint closes as its link is dropped, so the hub sees the client has gone at once, not once the connection
/// has idled out.
const CLOSE_WITHIN: Duration = Duration::from_secs(1);

/// A held lock says a hub is there, and the process ID in it that it's this one, since a hub that stopped can be
/// replaced at once.
#[derive(Clone)]
struct Hub {
    lock: PathBuf,
    /// `None` for a hub of a build that didn't write it.
    pid: Option<u32>,
}

impl Hub {
    fn of(lock: &Path) -> Self {
        Self { lock: lock.to_path_buf(), pid: pid_in(lock) }
    }

    fn is_there(&self) -> bool {
        hub_runs(&self.lock) && self.pid.is_none_or(|pid| pid_in(&self.lock).is_none_or(|now| now == pid))
    }
}

/// Connects to the hub on this machine and says hello. The client lists its key under the name of the process it's in,
/// `cli` or `desktop`, whatever the introduction names.
pub fn connect_local(
    runtime: &Handle,
    paths: &Paths,
    introduction: impl Into<Introduction>,
) -> client_core::Result<Connection> {
    // Allow a starting hub to recover before it serves the first stream.
    const WITHIN: Duration = Duration::from_secs(20);
    let deadline = Instant::now() + WITHIN;
    reach(runtime, paths, Offer::Application)?.connect(introduction.into(), deadline)
}

/// Opens a connection to the hub on this machine, which hasn't said hello.
pub fn open_local(runtime: &Handle, paths: &Paths) -> client_core::Result<Connection> {
    Connection::over(dial(runtime, paths)?)
}

/// Connect without starting a missing hub or opening a companion connection on Client 7.
pub fn connect_running(
    runtime: &Handle,
    paths: &Paths,
    introduction: impl Into<Introduction>,
) -> client_core::Result<Connection> {
    connect_local(runtime, paths, Introduction { control: ControlConnection::Omit, ..introduction.into() })
}

/// A starting or stopping hub can hold the lock without answering a dial.
pub fn is_running(paths: &Paths) -> bool {
    hub_runs(&paths.lock)
}

/// Returns once the hub has exited.
pub fn stop_hub(runtime: &Handle, paths: &Paths) -> client_core::Result<()> {
    stop(runtime, paths, None)
}

/// Leave a replacement alone if the hub the user was asked about has gone.
pub fn stop_hub_if_still(runtime: &Handle, paths: &Paths, pid: u32) -> client_core::Result<()> {
    stop(runtime, paths, Some(pid))
}

fn stop(runtime: &Handle, paths: &Paths, pid: Option<u32>) -> client_core::Result<()> {
    let hub = match connect_running(runtime, paths, "cli") {
        Ok(hub) => hub,
        Err(e) if client_core::hub_is_missing(&e) && !is_running(paths) => return Ok(()),
        Err(e) => return Err(e),
    };
    if let Some(pid) = pid
        && hub.hub_status()?.pid != pid
    {
        return Ok(());
    }
    hub.stop_hub()
}

/// Dials the hub on this machine by its address file, and lists this client's key for it to admit. Only a hub holding
/// its lock is dialed, since one that has gone leaves its address file behind. An error of kind
/// [`io::ErrorKind::NotFound`] is no hub, or one that hasn't bound its endpoint, as one that's starting hasn't.
pub fn dial(runtime: &Handle, paths: &Paths) -> Result<Transport, ClientError> {
    reach(runtime, paths, Offer::Control)?.control()
}

fn reach(runtime: &Handle, paths: &Paths, offer: Offer) -> client_core::Result<client_dial::Channel> {
    let other = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
    if !hub_runs(&paths.lock) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no hub is running").into());
    }
    let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    if !address_file.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the hub has no address file").into());
    }
    let (key, name) = crate::client_keys::client_key()?;
    let (list, lock) = (paths.authorized_clients.clone(), paths.lock.clone());
    let channel_runtime = runtime.clone();
    let transport = block_on(runtime, async move {
        let endpoint = ClientEndpoint::bind(&key).await.map_err(|e| other(&e))?;
        client_list::add(&list, &endpoint.key(), &name).map_err(|e| other(&e))?;
        let dialed = match endpoint.negotiate(&address_file, offer).await {
            Ok(dialed) => dialed,
            Err(e) => {
                let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
                return Err(match e {
                    DialError::NotListed => io::Error::new(io::ErrorKind::PermissionDenied, e).into(),
                    _ => client_dial::refused_or_unreached(e),
                });
            }
        };
        let hub = Hub::of(&lock);
        close_when_the_hub_goes(hub.clone(), dialed.connection().clone());
        Ok::<_, ClientError>(client_dial::Channel::new(dialed, channel_runtime, Some(Box::new(move || hub.is_there()))))
    })??;
    Ok(transport)
}

/// The hub holds its lock for as long as it runs, and takes it before it binds its endpoint. A stopping hub still holds
/// it briefly after its endpoint has gone.
pub(crate) fn hub_runs(lock: &Path) -> bool {
    let Ok(file) = std::fs::File::open(lock) else { return false };
    matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

fn pid_in(lock: &Path) -> Option<u32> {
    std::fs::read_to_string(lock).ok()?.trim().parse().ok()
}

const LOOK_FOR_THE_HUB_EVERY: Duration = Duration::from_millis(50);

/// The operating system lets go of the lock however the hub's process ends, so a client learns a crashed hub has gone
/// at once, not once the connection has idled out.
#[expect(clippy::disallowed_methods, reason = "the pace a client looks again whether the hub is still there")]
fn close_when_the_hub_goes(hub: Hub, connection: Dialed) {
    let watch = move || {
        while connection.close_reason().is_none() {
            if !hub.is_there() {
                connection.close(0u32.into(), b"the hub has gone");
                return;
            }
            std::thread::sleep(LOOK_FOR_THE_HUB_EVERY);
        }
    };
    // A client that can't start the thread still finds out as the connection idles out.
    let _ = std::thread::Builder::new().name("hub-watch".to_string()).spawn(watch);
}

#[cfg(test)]
mod tests {
    use client_core::stand_in_hub::{self, Does, StandIn};

    use super::*;

    #[test]
    fn a_hub_is_gone_once_another_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("hub.lock");
        std::fs::write(&lock, "41").unwrap();
        let held = std::fs::File::options().write(true).open(&lock).unwrap();
        held.lock().unwrap();
        let hub = Hub::of(&lock);
        assert_eq!(hub.pid, Some(41));
        assert!(hub.is_there(), "the same hub, as the lock says 41");

        std::fs::write(&lock, "42").unwrap();
        assert!(!hub.is_there(), "another hub holds it now");
    }

    #[test]
    fn a_hub_runs_while_its_lock_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("hub.lock");
        assert!(!hub_runs(&lock), "no hub has been here");

        let held = std::fs::File::create(&lock).unwrap();
        held.lock().unwrap();
        assert!(hub_runs(&lock));

        drop(held);
        // A child that another test's thread starts holds every file this process has open, and so the lock, until it
        // runs its own program.
        waiting::thread::wait("the lock to be released", || !hub_runs(&lock));
    }

    /// Only the hub's user can write its address file, so a client dials only the key it names, and another endpoint
    /// where it says isn't taken for the hub, as another user's named pipe could be on Windows (#430).
    #[test]
    fn a_client_reaches_only_the_hub_whose_key_its_address_file_names() {
        crate::tests::use_test_keys();
        let (dir, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (paths, other) = (crate::tests::paths_in(dir.path()), crate::tests::paths_in(elsewhere.path()));
        let (stand_in, other_stand_in) = (dir.path().join("stand-in.sock"), elsewhere.path().join("stand-in.sock"));
        stand_in_hub::listen(&stand_in, |_| Does::Nothing);
        StandIn::default().as_companion().to_every_connection().listen(&other_stand_in, |_| Does::Nothing);
        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        let _hub = crate::Door::holding_the_lock(&paths, &stand_in).unwrap();
        let _other = crate::Door::holding_the_lock(&other, &other_stand_in).unwrap();
        // The other admits this client, so only the key can tell them apart.
        connect_local(runtime.handle(), &other, "test").unwrap();
        let address_file = |paths: &Paths| paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
        let address = |paths: &Paths| connection_iroh::address_file::read(&address_file(paths)).unwrap();
        let other_place = protocol::dialing::HubAddress { direct: address(&other).direct, ..address(&paths) };
        hub_endpoint::address_file::write(&address_file(&paths), &other_place).unwrap();

        let reached = connect_local(runtime.handle(), &paths, "test");

        assert!(reached.is_err(), "it took the other for the hub");
    }

    /// One that has gone leaves its address file behind, and something else can be listening where it says. A client
    /// closes a connection to a hub whose lock isn't held anyway, but not before dialing it, which can take as long as
    /// a handshake may.
    #[test]
    fn a_hub_whose_lock_nothing_holds_isnt_dialed() {
        crate::tests::use_test_keys();
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let stand_in = dir.path().join("stand-in.sock");
        stand_in_hub::listen(&stand_in, |_| Does::Nothing);
        let _door = crate::Door::open(&paths, &stand_in).unwrap();

        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        let refused = connect_local(runtime.handle(), &paths, "test").err().unwrap();

        assert!(
            matches!(&refused, ClientError::Io(e) if e.kind() == io::ErrorKind::NotFound),
            "it dialed: {refused:?}"
        );
    }
}
