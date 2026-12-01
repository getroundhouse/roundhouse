use std::future::Future;
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use client_core::{Ends, Transport};
use client_endpoint::{ClientEndpoint, Connection as Dialed, ConnectionError, NOT_LISTED, RecvStream, SendStream};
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
pub fn block_on<F: Future + Send>(future: F) -> io::Result<F::Output>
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
    /// For a hub on this machine, whether it's still running, which its lock says.
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

struct Reader {
    recv: RecvStream,
    connection: Dialed,
}

struct Writer {
    send: SendStream,
    connection: Dialed,
}

/// What [`wire`] makes.
pub struct Wire {
    pub transport: Transport,
}

/// The stream a dialed connection opened, as the bytes `client-core` reads and writes. `hub_runs` is given for a hub on
/// this machine, and says whether it's running: a client that asked it to stop waits for that to be false, since the hub
/// closes its connections before it has finished. A hub elsewhere gives none.
pub fn wire(
    dialed: client_endpoint::Dialed,
    endpoint: Arc<ClientEndpoint>,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
) -> Wire {
    let connection = dialed.connection;
    let reader = Reader { recv: dialed.recv, connection: connection.clone() };
    let writer = Writer { send: dialed.send, connection: connection.clone() };
    Wire { transport: Transport::new(reader, writer, Link { connection, endpoint, hub_runs }) }
}

impl Ends for Link {
    fn end(&self) {
        self.connection.close(0u32.into(), b"the client closed it");
    }

    fn on_this_machine(&self) -> bool {
        self.hub_runs.is_some()
    }

    /// The hub closes this connection as it closes its endpoint, before it has finished, where a socket stays open until
    /// its process is gone, so a client that has asked a hub to stop waits for the hub's lock to be let go of as well, to
    /// know it has stopped, and that the next hub can start.
    #[expect(
        clippy::disallowed_methods,
        reason = "the pace a client looks again whether the hub it asked to stop has let go of its lock"
    )]
    fn hub_has_gone(&self, deadline: Instant) -> bool {
        let Some(runs) = &self.hub_runs else { return true };
        while runs() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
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
        Some(ConnectionError::ApplicationClosed(closed)) if closed.error_code == NOT_LISTED.into() => {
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
