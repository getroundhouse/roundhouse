//! Reaching the hub on this machine over iroh, as `docs/decisions/clients-dial-the-hub.md` says. It's apart from
//! `client-core`, which a phone uses too, since only a client on the hub's machine dials it by a key kept in a file.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use client_core::{ClientError, Connection, HubAdmin, Introduction, Transport};
use client_endpoint::{ClientEndpoint, Connection as Dialed, DialError};
use dialing::client_list;
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};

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

/// Connects to the hub and says hello, over iroh and never the socket, so it works only where the hub serves clients
/// over iroh. The client lists its key under the name of the process it's in, `cli` or `desktop`, whatever the
/// introduction names.
pub fn connect_dialed(paths: &Paths, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
    let introduction = introduction.into();
    let connection = Connection::over(dial(paths)?)?;
    connection.hello(introduction)?;
    Ok(connection)
}

pub fn connect_local(paths: &Paths, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
    let introduction = introduction.into();
    let connection = open_local(paths)?;
    connection.hello(introduction)?;
    Ok(connection)
}

/// Opens a connection to the hub over iroh, or by the socket where the hub has no endpoint a client may dial, as a hub
/// of the build before has none, and a client has to be able to stop and restart it. Only a hub holding its lock is
/// dialed, so a stand-in for a hub, which holds none, is reached by its socket. It hasn't said hello.
pub fn open_local(paths: &Paths) -> client_core::Result<Connection> {
    let dialed = hub_runs(&paths.lock).then(|| dial(paths)).and_then(Result::ok);
    match dialed {
        Some(dialed) => Connection::over(dialed),
        None => Connection::open(&paths.socket),
    }
}

pub fn admin(paths: &Paths) -> client_core::Result<HubAdmin> {
    Ok(HubAdmin::over(open_local(paths)?))
}

/// Returns once the hub has exited.
pub fn stop_hub(paths: &Paths) -> client_core::Result<()> {
    client_core::stop_hub_by(|| admin(paths))
}

pub fn stop_hub_if_still(paths: &Paths, pid: u32) -> client_core::Result<()> {
    client_core::stop_hub_if_still_by(|| admin(paths), pid)
}

/// Dials the hub on this machine by its address file, and lists this client's key for it to admit. An error of kind
/// [`io::ErrorKind::NotFound`] is a hub that hasn't bound its endpoint, as one that's starting hasn't.
pub fn dial(paths: &Paths) -> Result<Transport, ClientError> {
    let other = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
    let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    if !address_file.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the hub has no address file").into());
    }
    let (key, name) = crate::client_keys::client_key()?;
    let (list, lock) = (paths.authorized_clients.clone(), paths.lock.clone());
    let transport = client_dial::block_on(async move {
        let endpoint = ClientEndpoint::bind(&key).await.map_err(|e| other(&e))?;
        client_list::add(&list, &endpoint.key(), &name).map_err(|e| other(&e))?;
        let dialed = match endpoint.dial(&address_file).await {
            Ok(dialed) => dialed,
            Err(e) => {
                let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
                let kind = if matches!(e, DialError::NotListed) {
                    io::ErrorKind::PermissionDenied
                } else {
                    io::ErrorKind::ConnectionRefused
                };
                return Err(io::Error::new(kind, e.to_string()));
            }
        };
        let hub = Hub::of(&lock);
        close_when_the_hub_goes(hub.clone(), dialed.connection.clone());
        Ok(client_dial::wire(dialed, endpoint.closer(), Some(Box::new(move || hub.is_there()))))
    })??;
    Ok(transport)
}

/// The hub holds its lock for as long as it runs, and takes it before it binds the socket or the endpoint.
fn hub_runs(lock: &Path) -> bool {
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
    use client_core::stand_in_hub::{self, Does};
    use protocol::client::ClientRequest;

    use super::*;

    fn paths_in(dir: &Path) -> Paths {
        let home = dir.to_str().unwrap().to_string();
        protocol::paths::resolve(|name| {
            matches!(name, protocol::paths::ENV_HOME | protocol::paths::HOME_VAR).then(|| home.clone())
        })
        .unwrap()
    }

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
        waiting::thread::until(Duration::from_secs(10), "the lock is still held", || !hub_runs(&lock));
    }

    /// A hub of the build before the client endpoint, whose loopback endpoint speaks no client protocol.
    #[test]
    fn a_hub_with_no_endpoint_for_clients_is_reached_by_its_socket() {
        static KEYS: std::sync::Once = std::sync::Once::new();
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        // Keys made for the tests, not the user's, set once for the process.
        KEYS.call_once(|| {
            let keys = Box::leak(Box::new(tempfile::tempdir().unwrap()));
            crate::use_client_keys(crate::ClientKeys::in_file_at(keys.path().join("cli.key")));
        });
        let lock = std::fs::File::create(&paths.lock).unwrap();
        lock.lock().unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let endpoint = runtime
            .block_on(dialing::HubEndpoint::bind(
                &dir.path().join("endpoint.json"),
                dialing::Relays::None,
                dialing::LOOPBACK_PORTS,
                None,
            ))
            .unwrap();
        let address = runtime.block_on(endpoint.address());
        runtime.spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let _ = incoming.await;
            }
        });
        dialing::address_file::write(&dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE), &address).unwrap();
        let asked = stand_in_hub::listen(&paths.socket, |_| Does::Nothing);

        let client = connect_local(&paths, "test").unwrap();
        let hello = asked.recv_timeout(Duration::from_secs(10)).unwrap();

        assert!(matches!(hello, ClientRequest::Hello(_)), "the stand-in on the socket was the hub reached: {hello:?}");
        assert!(client.hub_on_this_machine());
    }

    #[test]
    fn a_hub_whose_lock_nothing_holds_is_reached_by_its_socket_alone() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());

        let refused = connect_local(&paths, "test");

        assert!(client_core::hub_is_missing(&refused.err().unwrap()));
    }
}
