use std::future::Future;
use std::io::{self, Read, Write};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use client_core::{Ends, Transport};
use client_endpoint::{Closer, Connection as Dialed, RecvStream, SendStream, not_listed};
use tokio::runtime::{Handle, Runtime};

/// How long the endpoint gets to say goodbye as its link is dropped, so the hub sees the client gone at once, not once the
/// connection idles out.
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

/// How long one write to the hub has, since a hub that stopped reading would otherwise hold it as long as the connection
/// lasts. Over it, the connection is closed and the client connects again.
const WRITE_WITHIN: Duration = Duration::from_secs(10);

struct Link {
    connection: Dialed,
    /// Closes the endpoint the connection was dialed from as the link is dropped, if nothing else holds it.
    endpoint: Option<Closer>,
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
    /// How long one write has: [`WRITE_WITHIN`], but for a test that can't wait that long.
    within: Duration,
}

/// The stream a dialed connection opened, as the bytes `client-core` reads and writes. `hub_runs` is given for a hub on this
/// machine: a client that asked it to stop waits for it to be false, since the hub closes its connections before it has finished.
pub fn wire(
    dialed: client_endpoint::Dialed,
    endpoint: Closer,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
) -> Transport {
    let connection = dialed.connection;
    let reader = Reader { recv: dialed.recv, connection: connection.clone() };
    let writer = Writer { send: dialed.send, connection: connection.clone(), within: WRITE_WITHIN };
    Transport::new(reader, writer, Link { connection, endpoint: Some(endpoint), hub_runs })
}

impl Ends for Link {
    fn end(&self) {
        // Not once the hub has closed it, since closing it again would put in place of why the hub did, such as that it
        // doesn't list this client's key, that this client did, and a client that asks why would be told nothing.
        if self.connection.close_reason().is_none() {
            self.connection.close(0u32.into(), b"the client closed it");
        }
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
        let Some(endpoint) = self.endpoint.take() else { return };
        let closing = async move {
            let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
        };
        let _ = block_on(closing);
    }
}

/// Says why a stream failed: a hub that refused this client's key, or one that has gone.
fn failed(connection: &Dialed, e: &dyn std::fmt::Display) -> io::Error {
    if connection.close_reason().as_ref().is_some_and(not_listed) {
        io::Error::new(io::ErrorKind::PermissionDenied, "the hub doesn't list this client's key")
    } else {
        io::Error::new(io::ErrorKind::ConnectionReset, e.to_string())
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
        match block_on(async { tokio::time::timeout(self.within, self.send.write(buf)).await })? {
            Ok(Ok(written)) => Ok(written),
            Ok(Err(e)) => Err(failed(&self.connection, &e)),
            Err(_) => {
                self.connection.close(0u32.into(), b"the hub didn't take what was sent");
                Err(io::Error::new(io::ErrorKind::TimedOut, format!("the hub took nothing sent in {:?}", self.within)))
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use client_endpoint::{ClientKey, PairedEndpoint, Route};

    use super::*;
    use crate::silent_hub::silent_hub;

    /// A hub that has stopped reading would otherwise hold the write for as long as the connection lasted, and the client
    /// would never learn the hub had gone.
    #[spec_link::spec("hubs/connecting.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
    #[test]
    fn a_write_the_hub_doesnt_take_in_time_fails_and_closes_the_connection() {
        let dir = tempfile::tempdir().unwrap();
        let key = ClientKey::make();
        let (hub, holding) = block_on(silent_hub(dir.path(), Some(&key))).unwrap();
        let address = hub.address();
        let (_endpoint, dialed) = block_on(async move {
            let endpoint = PairedEndpoint::of(&key, Route::Any, &address).await.unwrap();
            let dialed = endpoint.dial(&address).await.unwrap();
            (endpoint, dialed)
        })
        .unwrap();
        let connection = dialed.connection.clone();
        let mut writer =
            Writer { send: dialed.send, connection: dialed.connection, within: Duration::from_millis(100) };
        let chunk = vec![0; 1 << 16];

        // Up to 64 MiB, far more than the hub's window for the stream, which fills as it reads none.
        let failed = (0..1_000).find_map(|_| writer.write(&chunk).err()).expect("every write was taken");

        assert_eq!(failed.kind(), io::ErrorKind::TimedOut, "{failed}");
        assert!(connection.close_reason().is_some(), "the connection is closed, so the client connects again");
        holding.abort();
    }
}
