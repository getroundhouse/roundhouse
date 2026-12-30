//! A stand-in for a hub, reached as a client on this machine reaches a hub: by the hub's lock and its loopback
//! endpoint.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use connection_iroh::Incoming;
use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays};
use protocol::client::chat_lists::{WorkspaceChange, WorkspaceIndex};
use protocol::client::hub::{Hub, HubService, HubStatus};
use protocol::client::v7::{ClientToHub, ClientV7};
use protocol::client::{CLIENT_PROTOCOL_VERSION, HubStatus as Reading};
use protocol::dialing::ClientProtocol;
use protocol::model::Rev;
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, LOOPBACK_WORKER_ENDPOINT_FILE, Paths};
use rrpc_iroh::Iroh;
use tokio::io::AsyncWriteExt as _;
use tokio::sync::oneshot;

/// How long the last of what a stand-in sent gets to reach its client, once the stand-in has hung up.
const DELIVERED_WITHIN: Duration = Duration::from_secs(1);

/// Lets a client on this machine reach a stand-in for a hub that serves the client protocol on a Unix socket, as it
/// reaches a hub. It binds a loopback endpoint that admits the clients in `authorized-clients`, writes where that is to
/// the address file, serves Client 7 and passes JSON through to the stand-in's socket. Dropping it closes the endpoint.
pub struct Door {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    /// The hub's lock, for a stand-in that doesn't take it itself. A client takes a hub to be running only while it's
    /// held.
    _lock: Option<File>,
}

impl Door {
    /// For a stand-in that holds the hub's lock itself, as one in a separate process does.
    ///
    /// # Errors
    ///
    /// If the endpoint can't be bound, or the address file written.
    pub fn open(paths: &Paths, stand_in: &Path) -> io::Result<Self> {
        Self::opened(paths, stand_in, None, Some(admission))
    }

    /// Serve a stand-in's process controls and empty workspace list on Client 7.
    pub fn with_application(paths: &Paths, stand_in: &Path, service: impl Hub) -> io::Result<Self> {
        let service = std::sync::Arc::new(service);
        Self::opened(
            paths,
            stand_in,
            None,
            Some(move || {
                let mut router = rrpc::Router::new(ClientToHub::spec());
                HubService::register(&mut router, service.clone());
                router.register("Workspaces.list", |_, _| {
                    Box::pin(async { rrpc::Feed::<_, WorkspaceChange>::new(WorkspaceIndex::default(), 0).response() })
                });
                router
            }),
        )
    }

    /// A hub from before Client 7, with only its explicit raw control path.
    pub fn control_only(paths: &Paths, stand_in: &Path) -> io::Result<Self> {
        Self::opened::<fn() -> rrpc::Router>(paths, stand_in, None, None)
    }

    /// Holds the hub's lock as well, for as long as it's open, for a stand-in in the test's process.
    ///
    /// # Errors
    ///
    /// If another holds the lock, or as [`Door::open`] says.
    pub fn holding_the_lock(paths: &Paths, stand_in: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(&paths.data_dir)?;
        let lock = File::create(&paths.lock)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "another holds the hub's lock")
            }
            std::fs::TryLockError::Error(e) => e,
        })?;
        Self::opened(paths, stand_in, Some(lock), Some(admission))
    }

    fn opened<F: Fn() -> rrpc::Router + Send + 'static>(
        paths: &Paths,
        stand_in: &Path,
        lock: Option<File>,
        application: Option<F>,
    ) -> io::Result<Self> {
        let key_file = paths.data_dir.join(LOOPBACK_WORKER_ENDPOINT_FILE);
        let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
        let clients = Clients {
            protocols: if application.is_some() { ClientProtocol::SUPPORTED } else { &[ClientProtocol::V6] },
            list: paths.authorized_clients.clone(),
            pairing: false,
        };
        let stand_in = stand_in.to_path_buf();
        let (opened, open) = mpsc::channel();
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::Builder::new().name("stand-in-door".to_string()).spawn(move || {
            match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime.block_on(serve(
                    &key_file,
                    &address_file,
                    &clients,
                    &stand_in,
                    &opened,
                    stopped,
                    application.as_ref(),
                )),
                Err(e) => {
                    let _ = opened.send(Err(e));
                }
            }
        })?;
        open.recv().map_err(|_| io::Error::other("the door's thread ended before it opened"))??;
        Ok(Self { stop: Some(stop), thread: Some(thread), _lock: lock })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn serve(
    key_file: &Path,
    address_file: &Path,
    clients: &Clients,
    stand_in: &Path,
    opened: &mpsc::Sender<io::Result<()>>,
    mut stopped: oneshot::Receiver<()>,
    application: Option<&impl Fn() -> rrpc::Router>,
) {
    let bound = async {
        let failed = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
        let endpoint = HubEndpoint::bind(key_file, Relays::None, LOOPBACK_PORTS, Some(clients)).await;
        let endpoint = endpoint.map_err(|e| failed(&e))?;
        endpoint.write_address_to(address_file.to_path_buf()).await.map_err(|e| failed(&e))?;
        Ok(endpoint)
    };
    let endpoint = match bound.await {
        Ok(endpoint) => endpoint,
        Err(e) => {
            let _ = opened.send(Err(e));
            return;
        }
    };
    let _ = opened.send(Ok(()));
    let mut passing = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            _ = &mut stopped => break,
            incoming = endpoint.accept() => {
                let Some(incoming) = incoming else { break };
                let router = application.map(|make| make());
                passing.spawn(pass_on(incoming, stand_in.to_path_buf(), router));
            }
        }
    }
    passing.abort_all();
    endpoint.close().await;
}

/// Carries what crosses one client's stream to and from a separate connection to the stand-in, until either end hangs
/// up.
async fn pass_on(incoming: Incoming, stand_in: PathBuf, router: Option<rrpc::Router>) {
    let Ok(connection) = incoming.await else { return };
    match ClientProtocol::selected(connection.alpn()) {
        Some(ClientProtocol::V7) => {
            let Some(router) = router else { return };
            let serving = rrpc_runtime::Connection::<ClientV7>::builder(Iroh::new(connection)).serve(router).start();
            if let Ok(serving) = serving {
                serving.closed().await;
            }
        }
        Some(ClientProtocol::V6 | ClientProtocol::Legacy) => pass_json(connection, stand_in).await,
        None => connection.close(0u32.into(), b"only clients come through here"),
    }
}

async fn pass_json(connection: connection_iroh::Connection, stand_in: PathBuf) {
    let Ok((mut send, mut recv)) = connection.accept_bi().await else { return };
    let Ok(stand_in) = tokio::net::UnixStream::connect(&stand_in).await else {
        connection.close(0u32.into(), b"the stand-in isn't listening");
        return;
    };
    let (mut read, mut write) = stand_in.into_split();
    let from_the_client = async {
        let _ = tokio::io::copy(&mut recv, &mut write).await;
        let _ = write.shutdown().await;
    };
    // The client reads what the stand-in sent before it hung up, before the connection closes.
    let from_the_stand_in = async {
        let _ = tokio::io::copy(&mut read, &mut send).await;
        let _ = send.finish();
        let _ = tokio::time::timeout(DELIVERED_WITHIN, send.stopped()).await;
    };
    tokio::select! {
        () = from_the_client => {}
        () = from_the_stand_in => {}
    }
    connection.close(0u32.into(), b"the stand-in hung up");
}

fn admission() -> rrpc::Router {
    let mut router = rrpc::Router::new(ClientToHub::spec());
    router.register("Hub.status", |_, _| {
        Box::pin(async {
            let reading = Reading {
                pid: std::process::id(),
                hub_version: "a".into(),
                protocol_version: CLIENT_PROTOCOL_VERSION,
                started_at_ms: 0,
                workers: 0,
                running_chats: 0,
                clients: 1,
                on_demand: false,
                started_by: None,
                build_number: None,
                running_setups: 0,
                requests: 0,
                keeping_awake: false,
                keeps_workers: false,
                oldest_protocol_version: None,
                oldest_running_worker_protocol: None,
                open_terminals: 0,
            };
            rrpc::Feed::<_, HubStatus>::new(HubStatus { through: Rev::default(), reading }, 0).response()
        })
    });
    router
}

#[cfg(test)]
mod tests {
    use client_core::stand_in_hub::{Does, StandIn};
    use protocol::client::ClientRequest;

    use super::*;

    #[test]
    fn a_client_reaches_a_stand_in_through_its_door_as_it_reaches_a_hub_until_it_closes() {
        crate::tests::use_test_keys();
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::tests::paths_in(dir.path());
        let stand_in = dir.path().join("stand-in.sock");
        let asked = StandIn::default().as_companion().listen(&stand_in, |_| Does::Nothing);
        let door = Door::holding_the_lock(&paths, &stand_in).unwrap();

        let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
        let client = crate::connect_local(runtime.handle(), &paths, "test").unwrap();
        let hello = asked.recv_timeout(waiting::LIMIT).expect("stand-in to receive hello");
        drop(door);
        let after = crate::connect_local(runtime.handle(), &paths, "test");

        assert!(matches!(hello, ClientRequest::Hello(_)), "the stand-in was asked: {hello:?}");
        assert!(client.hub_on_this_machine());
        assert!(after.is_err_and(|e| client_core::hub_is_missing(&e)), "no hub, once the door has closed");
    }
}
