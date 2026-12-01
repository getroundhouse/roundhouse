//! Reaching the hub on this machine over iroh, as `docs/decisions/clients-dial-the-hub.md` says: the client lists its own
//! key in the hub's data directory, dials the hub's loopback endpoint where the address file there says it is, and the
//! hub admits it by the key it proves. The one stream it opens carries the same lines the socket does, so `client-core`
//! reads and writes it as it does a socket's, through `client-dial`. It's here since only a client that starts a hub on its
//! own machine dials one by a key kept in a file.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use client_core::{ClientError, Connection, HubAdmin, Introduction, Transport};
use dialing::{ClientEndpoint, Connection as Dialed, client_list};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};

/// How long the endpoint gets to say goodbye to the hub as its link is dropped, which it does so the hub sees the
/// client has gone at once, not once its connection has idled out.
const CLOSE_WITHIN: Duration = Duration::from_secs(1);

/// The hub a link is to, which its data directory's lock says is there while a process holds it, and its process ID,
/// which that hub wrote in the lock, says is this one and not the next, since a hub that's stopped, or crashed, can be
/// replaced at once, as the app does, and a lock held by the next says nothing of this one.
#[derive(Clone)]
struct Hub {
    lock: PathBuf,
    /// The process ID the lock had as the client connected, if it had one: a hub of the build before the ID was
    /// written has none.
    pid: Option<u32>,
}

impl Hub {
    fn of(lock: &Path) -> Self {
        Self { lock: lock.to_path_buf(), pid: pid_in(lock) }
    }

    /// Whether the hub is still running: a process holds the lock, and it's still the one the client connected to.
    fn is_there(&self) -> bool {
        hub_runs(&self.lock) && self.pid.is_none_or(|pid| pid_in(&self.lock).is_none_or(|now| now == pid))
    }
}

/// Connects to the hub on this machine whose files `paths` names, over iroh and not its socket. The client lists its key
/// in the hub's data directory under the name of the client this process is, `cli` or `desktop`, whatever the introduction
/// names. The hub admits it by its key, so it works only where the hub serves clients over iroh.
pub fn connect_dialed(paths: &Paths, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
    let introduction = introduction.into();
    let connection = Connection::over(transport(paths)?)?;
    connection.hello(introduction)?;
    Ok(connection)
}

/// Connects to the hub on this machine whose files `paths` names, as [`open_local`] says, and says hello. It's what a
/// client on the hub's machine does to use the hub.
pub fn connect_local(paths: &Paths, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
    let introduction = introduction.into();
    let connection = open_local(paths)?;
    connection.hello(introduction)?;
    Ok(connection)
}

/// A connection to the hub on this machine whose files `paths` names, as `docs/decisions/clients-dial-the-hub.md` says
/// every client reaches it, over iroh, or by its socket if it has no endpoint a client may dial: a hub of the build
/// before this one, or one that's starting and hasn't bound it. A client of this build has to be able to check, stop
/// and restart the hub of the build before, as `docs/principles/versions.md` says. Whether a hub runs at all is its
/// lock's to say, so a hub that isn't there isn't waited for, and a stand-in for a hub, which holds none, is reached
/// by its socket. It hasn't said hello.
pub fn open_local(paths: &Paths) -> client_core::Result<Connection> {
    let dialed = hub_runs(&paths.lock).then(|| transport(paths)).and_then(Result::ok);
    match dialed {
        Some(dialed) => Connection::over(dialed),
        None => Connection::open(&paths.socket),
    }
}

/// Administers the hub on this machine whose files `paths` names, reached as [`open_local`] says.
pub fn admin(paths: &Paths) -> client_core::Result<HubAdmin> {
    Ok(HubAdmin::over(open_local(paths)?))
}

/// Stops the hub on these paths, and returns once it has exited, as [`client_core::stop_hub`] does the hub at a socket.
pub fn stop_hub(paths: &Paths) -> client_core::Result<()> {
    client_core::stop_hub_by(|| admin(paths))
}

/// Stops the hub on these paths only if it's still the one with this `pid`, as [`client_core::stop_hub_if_still`] does
/// the hub at a socket.
pub fn stop_hub_if_still(paths: &Paths, pid: u32) -> client_core::Result<()> {
    client_core::stop_hub_if_still_by(|| admin(paths), pid)
}

/// The transport to the hub of `paths`. An error of kind
/// [`io::ErrorKind::NotFound`] is a hub that has never bound its endpoint, as there's no address file.
fn transport(paths: &Paths) -> Result<Transport, ClientError> {
    let other = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
    let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    if !address_file.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the hub has no address file").into());
    }
    let (key, name) = crate::client_keys::client_key()?;
    let (list, lock) = (paths.authorized_clients.clone(), paths.lock.clone());
    let wire = client_dial::block_on(async move {
        let endpoint = Arc::new(ClientEndpoint::bind(&key).await.map_err(|e| other(&e))?);
        client_list::add(&list, &endpoint.key(), &name).map_err(|e| other(&e))?;
        let dialed = match endpoint.dial(&address_file).await {
            Ok(dialed) => dialed,
            Err(e) => {
                let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
                return Err(io::Error::new(io::ErrorKind::ConnectionRefused, e.to_string()));
            }
        };
        let hub = Hub::of(&lock);
        close_when_the_hub_goes(hub.clone(), dialed.connection.clone());
        Ok(client_dial::wire(dialed, endpoint, Some(Box::new(move || hub.is_there()))))
    })??;
    Ok(wire.transport)
}

/// Whether a hub runs on the data directory whose lock is `lock`, which the hub holds for as long as it runs, and holds
/// before it binds the socket or the endpoint.
fn hub_runs(lock: &Path) -> bool {
    let Ok(file) = std::fs::File::open(lock) else { return false };
    matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))
}

/// The process ID the hub that holds `lock` wrote in it, if it wrote one.
fn pid_in(lock: &Path) -> Option<u32> {
    std::fs::read_to_string(lock).ok()?.trim().parse().ok()
}

/// How often a link looks whether its hub is still there.
const LOOK_FOR_THE_HUB_EVERY: Duration = Duration::from_millis(50);

/// Closes `connection` once `hub` is gone, which the operating system lets go of its lock for as its process ends
/// however it ends, so a client learns a hub that was killed or crashed has gone as a socket's end of file told it, not
/// once the connection has idled out. Ends by itself once the connection has closed.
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

    /// The paths of a hub whose data directory is `dir`.
    fn paths_in(dir: &Path) -> Paths {
        let home = dir.to_str().unwrap().to_string();
        protocol::paths::resolve(|name| {
            matches!(name, protocol::paths::ENV_HOME | protocol::paths::HOME_VAR).then(|| home.clone())
        })
        .unwrap()
    }

    /// A hub that stopped is replaced at once, so a lock that's held says nothing of the hub a client was connected to
    /// once another's process ID is in it, which is how the one a client asked to stop is told from the one that took
    /// its place.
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

    /// What says a hub has gone, since its connection closes before it has finished, is its lock: held while it runs, and
    /// let go of as it exits, and not there at all where no hub has been.
    #[test]
    fn a_hub_runs_while_its_lock_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("hub.lock");
        assert!(!hub_runs(&lock), "no hub has been here");

        let held = std::fs::File::create(&lock).unwrap();
        held.lock().unwrap();
        assert!(hub_runs(&lock));

        drop(held);
        assert!(!hub_runs(&lock), "the hub let go of it");
    }

    /// A hub of the build before the client endpoint: it runs, which its lock says, and its loopback endpoint, which a
    /// worker dials, speaks no client protocol. A client of this build reaches it by its socket, as
    /// `docs/principles/versions.md` needs of a client that checks, stops and restarts the hub of the build before it.
    #[test]
    fn a_hub_with_no_endpoint_for_clients_is_reached_by_its_socket() {
        static KEYS: std::sync::Once = std::sync::Once::new();
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        // Not the user's, for every test of this process, once.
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
        // As an older hub does, which accepts a connection and finds it speaks nothing it knows.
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

    /// A hub that isn't running isn't waited for, whatever address file or socket an earlier one left.
    #[test]
    fn a_hub_whose_lock_nothing_holds_is_reached_by_its_socket_alone() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());

        let refused = connect_local(&paths, "test");

        assert!(client_core::hub_is_missing(&refused.err().unwrap()));
    }
}
