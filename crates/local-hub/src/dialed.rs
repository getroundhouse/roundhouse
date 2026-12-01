//! Reaching the hub on this machine over iroh, as `docs/decisions/clients-dial-the-hub.md` says: the client lists its own
//! key in the hub's data directory, dials the hub's loopback endpoint where the address file there says it is, and the
//! hub admits it by the key it proves. The one stream it opens carries the same lines the socket does, so `client-core`
//! reads and writes it as it does a socket's: on threads that block. iroh's endpoint runs on a runtime of its own, which
//! every link of the process shares. It's here and not in `client-core`, which a phone uses too, and which has no async
//! runtime, since only a client that starts a hub on its own machine dials one by a key kept in a file.

use std::future::Future;
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use client_core::{ClientError, Connection, Ends, Introduction, Transport};
use dialing::{ClientEndpoint, Connection as Dialed, ConnectionError, RecvStream, SendStream, client_list};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};
use tokio::runtime::{Handle, Runtime};

/// How long the endpoint gets to say goodbye to the hub as its link is dropped, which it does so the hub sees the
/// client has gone at once, not once its connection has idled out.
const CLOSE_WITHIN: Duration = Duration::from_secs(1);

fn runtime() -> io::Result<&'static Runtime> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    let started = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("hub-client-iroh")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
    });
    started.as_ref().map_err(|e| io::Error::other(format!("starting the runtime iroh runs on: {e}")))
}

/// Runs `future` on the client's runtime and waits for it, from a thread that may be inside another runtime, such as a
/// test's, where waiting on this one directly isn't allowed.
fn block_on<F: Future + Send>(future: F) -> io::Result<F::Output>
where
    F::Output: Send,
{
    let runtime = runtime()?;
    if Handle::try_current().is_ok() {
        std::thread::scope(|scope| {
            scope
                .spawn(|| runtime.block_on(future))
                .join()
                .map_err(|_| io::Error::other("the wait for iroh ended in a panic"))
        })
    } else {
        Ok(runtime.block_on(future))
    }
}

/// What holds the connection open, and ends it.
struct Link {
    connection: Dialed,
    endpoint: Arc<ClientEndpoint>,
}

struct Reader {
    recv: RecvStream,
    connection: Dialed,
}

struct Writer {
    send: SendStream,
    connection: Dialed,
}

/// Connects to the hub on this machine whose files `paths` names, over iroh and not its socket, as the client the
/// introduction names, which is the name its key is kept under, in the hub's data directory, and listed under. The hub
/// admits it by its key, which it lists itself, so it works only where the hub serves clients over iroh.
pub fn connect_dialed(paths: &Paths, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
    let introduction = introduction.into();
    let connection = Connection::over(transport(paths, &introduction.client)?)?;
    connection.hello(introduction)?;
    Ok(connection)
}

/// The transport to the hub of `paths`, dialed as the client called `client`. An error of kind
/// [`io::ErrorKind::NotFound`] is a hub that has never bound its endpoint, as there's no address file.
fn transport(paths: &Paths, client: &str) -> Result<Transport, ClientError> {
    let other = |e: &dyn std::fmt::Display| io::Error::other(e.to_string());
    let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    if !address_file.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the hub has no address file").into());
    }
    let key = crate::client_keys::client_key()?;
    let (list, name) = (paths.authorized_clients.clone(), client.to_string());
    let (reader, writer, link) = block_on(async move {
        let endpoint = Arc::new(ClientEndpoint::bind(&key).await.map_err(|e| other(&e))?);
        client_list::add(&list, &endpoint.key(), &name).map_err(|e| other(&e))?;
        let dialed = match endpoint.dial(&address_file).await {
            Ok(dialed) => dialed,
            Err(e) => {
                endpoint.close().await;
                return Err(io::Error::new(io::ErrorKind::ConnectionRefused, e.to_string()));
            }
        };
        let connection = dialed.connection;
        let reader = Reader { recv: dialed.recv, connection: connection.clone() };
        let writer = Writer { send: dialed.send, connection: connection.clone() };
        Ok((reader, writer, Link { connection, endpoint }))
    })??;
    Ok(Transport::new(reader, writer, link))
}

impl Ends for Link {
    fn end(&self) {
        self.connection.close(0u32.into(), b"the client closed it");
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.end();
        let endpoint = self.endpoint.clone();
        let closing = async move {
            let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
        };
        let _ = block_on(closing);
    }
}

/// Says why a stream failed: a hub that refused this client's key, or one that has gone.
fn failed(connection: &Dialed, e: &dyn std::fmt::Display) -> io::Error {
    match connection.close_reason() {
        Some(ConnectionError::ApplicationClosed(closed)) if closed.error_code == client_list::NOT_LISTED.into() => {
            io::Error::new(io::ErrorKind::PermissionDenied, "the hub doesn't list this client's key")
        }
        _ => io::Error::new(io::ErrorKind::ConnectionReset, e.to_string()),
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match block_on(self.recv.read(buf))? {
            Ok(read) => Ok(read.unwrap_or(0)),
            Err(e) => Err(failed(&self.connection, &e)),
        }
    }
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match block_on(self.send.write(buf))? {
            Ok(written) => Ok(written),
            Err(e) => Err(failed(&self.connection, &e)),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
