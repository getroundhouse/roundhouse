use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::diagnostics::{IpVersion, Network, Path, Progress};
use client_core::runtime::spawn_owned;
use client_core::{Ends, Transport};
use client_endpoint::{Closer, not_listed};
use connection_iroh::{Connection as Dialed, RecvStream, SendStream, TransportAddr};
use tokio::runtime::{Handle, RuntimeFlavor};

use crate::block_on;

/// How long the endpoint gets to say goodbye as its link is dropped, so the hub sees the client gone at once, not once
/// the connection idles out.
const CLOSE_WITHIN: Duration = Duration::from_secs(1);

/// How long one write to the hub has, since a hub that stopped reading would otherwise hold it as long as the
/// connection lasts. Over it, the connection is closed and the client connects again.
const WRITE_WITHIN: Duration = Duration::from_secs(10);

pub(crate) struct Link {
    // Goes at client protocol 7. Only a JSON control connection can open these streams.
    calls: Option<connection_rpc::Calls>,
    application: Option<crate::v7::Application>,
    pub(crate) connection: Dialed,
    /// Closes the endpoint the connection was dialed from as the link is dropped, if nothing else holds it.
    endpoint: Option<Closer>,
    /// For a hub on this machine, whether it's still running, which its lock says.
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    runtime: Handle,
}

impl Link {
    pub(crate) fn new(
        runtime: Handle,
        connection: Dialed,
        endpoint: Closer,
        hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
        application: Option<crate::v7::Application>,
    ) -> Self {
        Self { calls: None, connection, endpoint: Some(endpoint), hub_runs, application, runtime }
    }
}

struct Reader {
    recv: RecvStream,
    connection: Dialed,
    runtime: Handle,
}

struct Writer {
    send: SendStream,
    connection: Dialed,
    runtime: Handle,
}

/// The stream a dialed connection opened, as the bytes `client-core` reads and writes. `hub_runs` is given for a hub on
/// this machine: a client that asked it to stop waits for it to be false, since the hub closes its connections before
/// it has finished.
pub fn wire(
    runtime: &Handle,
    dialed: client_endpoint::Dialed,
    endpoint: Closer,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
) -> Transport {
    with_application(runtime, dialed, endpoint, hub_runs, None)
}

pub(super) fn with_application(
    runtime: &Handle,
    dialed: client_endpoint::Dialed,
    endpoint: Closer,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    application: Option<crate::v7::Application>,
) -> Transport {
    let connection = dialed.connection;
    let reader = Reader { recv: dialed.recv, connection: connection.clone(), runtime: runtime.clone() };
    let writer = Writer { send: dialed.send, connection: connection.clone(), runtime: runtime.clone() };
    let mut link = Link::new(runtime.clone(), connection, endpoint, hub_runs, application);
    link.calls = Some(connection_rpc::Calls::new(link.connection.clone()));
    Transport::new(reader, writer, link)
}

pub(super) fn scheduler(
    runtime: Handle,
) -> impl Fn(client_core::Work) -> io::Result<client_core::Scheduled> + Send + Sync + 'static {
    move |work| Ok(Box::new(spawn_owned(&runtime, work)))
}

impl client_core::Streams for Link {
    fn follow(&self, take: Box<dyn Fn(protocol::client::HubFrame) -> bool + Send + Sync>) -> io::Result<()> {
        // Feed delivery lasts until the link closes.
        spawn_owned(&self.runtime, connection_rpc::feeds::receive(self.connection.clone(), take)).detach();
        Ok(())
    }

    fn call(
        &self,
        request: &[u8],
        route: protocol::rpc::Route,
        progress: Option<&mut Progress>,
    ) -> Result<Vec<u8>, client_core::ClientError> {
        let calls = self.calls.as_ref().ok_or(rrpc::Error::Unsupported)?;
        let answer = if let Some(progress) = progress {
            let result = block_on(
                &self.runtime,
                calls.call_observed(
                    request,
                    route,
                    || progress.sending = Some(Instant::now()),
                    || progress.first_byte = Some(Instant::now()),
                ),
            )?;
            if result.is_ok() {
                progress.received = Some(Instant::now());
            }
            result
        } else {
            block_on(&self.runtime, calls.call(request, route))?
        };
        match answer {
            Err(_) if self.connection.close_reason().is_some() => Err(client_core::ClientError::Disconnected),
            result => result.map_err(client_core::ClientError::Io),
        }
    }
}

fn relay_host(addr: &TransportAddr) -> Option<Arc<str>> {
    let TransportAddr::Relay(url) = addr else { return None };
    let host = url.host_str()?.trim_end_matches('.');
    Some(match url.port() {
        Some(port) => format!("{host}:{port}").into(),
        None => host.into(),
    })
}

fn record_path(reading: &mut Network, addr: &TransportAddr, selected: bool, rtt: Duration) {
    let path = match addr {
        TransportAddr::Relay(_) => {
            if selected || reading.relay.is_none() {
                reading.relay = relay_host(addr);
            }
            Path::Relay
        }
        TransportAddr::Ip(addr) if addr.ip().is_loopback() => Path::Loopback,
        TransportAddr::Ip(addr) => {
            let family = if addr.is_ipv4() { IpVersion::V4 } else { IpVersion::V6 };
            if selected || reading.direct.is_none() {
                reading.direct = Some(family);
            }
            Path::Direct(family)
        }
        _ => return,
    };
    if selected {
        reading.path = Some(path);
        reading.rtt = Some(rtt);
    }
}

pub(super) fn network(connection: &Dialed) -> Network {
    let paths = connection.paths();
    let mut reading = Network::default();
    for path in &paths {
        record_path(&mut reading, path.remote_addr(), path.is_selected(), path.rtt());
    }
    let stats = connection.stats();
    Network {
        received: stats.udp_rx.bytes,
        sent: stats.udp_tx.bytes,
        packets: stats.sent_packets,
        lost: stats.lost_packets,
        ..reading
    }
}

impl Ends for Link {
    fn network(&self) -> Option<Network> {
        let control = network(&self.connection);
        let (Some(_), Some(app)) = (&self.calls, &self.application) else { return Some(control) };
        let mut app = app.network();
        // Both connections belong to this generation. Keep the route and RTT from the primary path.
        app.received += control.received;
        app.sent += control.sent;
        app.packets += control.packets;
        app.lost += control.lost;
        Some(app)
    }

    fn hub_key(&self) -> Option<String> {
        Some(connection_iroh::remote_key(&self.connection))
    }

    fn client_key(&self) -> Option<String> {
        Some(self.endpoint.as_ref()?.key())
    }

    fn streams(&self) -> Option<&dyn client_core::Streams> {
        self.calls.as_ref().map(|_| self as _)
    }

    fn end(&self) {
        if let Some(app) = &self.application {
            app.end();
        }
        // Not once the hub has closed it, since closing it again would put in place of why the hub did, such as that it
        // doesn't list this client's key, that this client did, and a client that asks why would be told nothing.
        if self.connection.close_reason().is_none() {
            self.connection.close(0u32.into(), b"the client closed it");
        }
    }

    fn on_this_machine(&self) -> bool {
        self.hub_runs.is_some()
    }

    /// The hub closes its endpoint before it exits. Wait for its lock before starting the next hub.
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
        if let Some(endpoint) = self.endpoint.take() {
            close(&self.runtime, endpoint);
        }
    }
}

pub(super) fn close(runtime: &Handle, endpoint: Closer) {
    let closing = async move {
        let _ = tokio::time::timeout(CLOSE_WITHIN, endpoint.close()).await;
    };
    if Handle::try_current()
        .is_ok_and(|current| current.id() == runtime.id() && current.runtime_flavor() == RuntimeFlavor::CurrentThread)
    {
        // A single-threaded runtime cannot block on itself during drop. Let it drive the close after Drop returns.
        spawn_owned(runtime, closing).detach();
        return;
    }
    let _ = block_on(runtime, closing);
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
        match block_on(&self.runtime, self.recv.read(buf))? {
            Ok(read) => Ok(read.unwrap_or(0)),
            Err(e) => Err(failed(&self.connection, &e)),
        }
    }
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match block_on(&self.runtime, async { tokio::time::timeout(WRITE_WITHIN, self.send.write(buf)).await })? {
            Ok(Ok(written)) => Ok(written),
            Ok(Err(e)) => Err(failed(&self.connection, &e)),
            Err(_) => {
                self.connection.close(0u32.into(), b"the hub didn't take what was sent");
                Err(io::Error::new(io::ErrorKind::TimedOut, format!("the hub took nothing sent in {WRITE_WITHIN:?}")))
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_an_endpoint_on_its_runtime_worker_does_not_deadlock() {
        const REPORT_WITHIN: Duration = CLOSE_WITHIN.saturating_mul(3);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let key = client_endpoint::ClientKey::make();
        let endpoint = block_on(runtime.handle(), client_endpoint::ClientEndpoint::bind(&key)).unwrap().unwrap();
        let closer = endpoint.closer();
        drop(endpoint);
        let (done, finished) = std::sync::mpsc::channel();
        let handle = runtime.handle().clone();
        runtime.spawn(async move {
            close(&handle, closer);
            done.send(()).unwrap();
        });
        assert_eq!(finished.recv_timeout(REPORT_WITHIN), Ok(()));
    }

    #[test]
    fn closing_an_endpoint_from_a_current_thread_runtime_does_not_deadlock() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let key = client_endpoint::ClientKey::make();
        runtime.block_on(async {
            let endpoint = client_endpoint::ClientEndpoint::bind(&key).await.unwrap();
            let closer = endpoint.closer();
            drop(endpoint);
            close(&Handle::current(), closer);
        });
    }

    fn open_paths<'a>(paths: impl Iterator<Item = (&'a TransportAddr, bool, Duration)>) -> Network {
        let mut reading = Network::default();
        for (addr, selected, rtt) in paths {
            record_path(&mut reading, addr, selected, rtt);
        }
        reading
    }

    #[test]
    fn the_selected_path_takes_precedence_over_a_backup_relay() {
        let v4 = TransportAddr::Ip("192.0.2.1:1234".parse().unwrap());
        let v6 = TransportAddr::Ip("[2001:db8::1]:1234".parse().unwrap());
        let relay = TransportAddr::Relay(connection_iroh::relay_url("https://active.example").unwrap());
        let backup = TransportAddr::Relay(connection_iroh::relay_url("https://backup.example").unwrap());
        let fast = Duration::from_millis(2);
        let slow = Duration::from_millis(90);
        let direct = open_paths([(&v4, false, slow), (&v6, true, fast), (&backup, false, slow)].into_iter());
        assert_eq!(direct.path, Some(Path::Direct(IpVersion::V6)));
        assert_eq!(direct.direct, Some(IpVersion::V6));
        assert_eq!(direct.relay.as_deref(), Some("backup.example"));
        assert_eq!(direct.rtt, Some(fast));

        let relayed = open_paths([(&relay, true, slow), (&backup, false, fast), (&v4, false, fast)].into_iter());
        assert_eq!(relayed.path, Some(Path::Relay));
        assert_eq!(relayed.direct, Some(IpVersion::V4));
        assert_eq!(relayed.relay.as_deref(), Some("active.example"));
        assert_eq!(relayed.rtt, Some(slow));

        let unselected = open_paths([(&v4, false, fast), (&relay, false, slow)].into_iter());
        assert_eq!((unselected.path, unselected.rtt), (None, None));
        assert_eq!(unselected.direct, Some(IpVersion::V4));
        assert_eq!(unselected.relay.as_deref(), Some("active.example"));
    }

    #[test]
    fn a_relay_reading_keeps_only_the_host_and_nonstandard_port() {
        let host = |url| relay_host(&TransportAddr::Relay(connection_iroh::relay_url(url).unwrap()));
        assert_eq!(host("https://euc1.relay.getroundhouse.dev.:443/").as_deref(), Some("euc1.relay.getroundhouse.dev"));
        assert_eq!(host("https://user@relay.example:8443/path?q=1").as_deref(), Some("relay.example:8443"));
        assert_eq!(host("http://[::1]:8080").as_deref(), Some("[::1]:8080"));
        assert!(relay_host(&TransportAddr::Ip("[::1]:1234".parse().unwrap())).is_none());
    }
}
