//! A provider whose machines sit behind a port mapping, such as a VM with a forwarded port, has its worker bind the
//! port and advertise the mapped address, so the hub opens a direct path to it.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context;
use protocol::dialing::WorkerTicket;
use tracing::{debug, info, warn};
use worker::DialFailed;
use worker_endpoint::{Admitted, DialError, WorkerEndpoint};

use crate::runtime::run_to_end;
use crate::worker_role::{Given, config};

/// The longest one dial may take, so a hub that's gone doesn't hold the worker in one attempt.
const DIAL_WITHIN: Duration = Duration::from_secs(10);

pub(crate) struct Dial {
    pub(crate) ticket: WorkerTicket,
    /// Any, if `None`.
    pub(crate) port: Option<u16>,
    pub(crate) advertise: Option<SocketAddr>,
    pub(crate) hub_address_file: Option<PathBuf>,
    /// Where the worker logs, when this starts it detached rather than running it, which takes its stderr too.
    pub(crate) detach: Option<PathBuf>,
}

pub(crate) const TICKET_ON_STDIN: &str = "-";

pub(crate) fn dial(
    mut given: Given,
    Dial { ticket, port, advertise, hub_address_file, detach }: Dial,
) -> anyhow::Result<()> {
    let on_stdin = ticket.as_str() == TICKET_ON_STDIN;
    let ticket = if on_stdin {
        WorkerTicket::from_stdin(std::io::stdin().lock()).context("reading the ticket from stdin")?
    } else {
        ticket
    };
    let read = ticket.read().context("reading the ticket")?;
    if let Some(log) = detach {
        return start_detached(on_stdin.then_some(&ticket), &log);
    }
    let ticket = read;
    let Some(claim) = worker::claim_to_serve(&given.state_dir)? else {
        info!(name: "worker.instance_taken", "Another worker has the instance");
        return Ok(());
    };
    let stops_with = std::mem::replace(&mut given.config.stops_with, Box::pin(std::future::pending()));
    let timers = given.config.worker_timers;
    let protocol = match (given.config.worker_protocol, ticket.protocol) {
        (crate::WorkerProtocol::Seven, _) | (_, protocol::dialing::WorkerProtocol::V7) => crate::WorkerProtocol::Seven,
        (crate::WorkerProtocol::Current, protocol::dialing::WorkerProtocol::Legacy) => crate::WorkerProtocol::Current,
    };
    let config = config(given, None)?;
    let served = run_to_end(async {
        let endpoint = WorkerEndpoint::bind(&ticket.hub, port, advertise, timers.hub_silent_within).await?;
        info!(name: "hub.dialing", key = endpoint.key(), port = ?port, advertise = ?advertise, "Dialing the hub");
        let hub = LookingUp { endpoint: &endpoint, file: hub_address_file, told_of_another: AtomicBool::new(false) };
        let served = match protocol {
            crate::WorkerProtocol::Current => {
                let dial = || async {
                    let Admitted { connection, send, recv, instance_id } =
                        hub.dial(|| endpoint.dial_admitted(&ticket.secret)).await?;
                    info!(name: "hub.admitted", %instance_id, "The hub admitted this worker");
                    // The connection closes once it's dropped, so it goes with the stream the hub writes on.
                    Ok((recv, Holding::new(send, connection.clone()), Some(connection)))
                };
                worker::serve_dialing(dial, config, timers.without_a_hub, stops_with).await
            }
            crate::WorkerProtocol::Seven => {
                let dial = || hub.dial(|| endpoint.dial_admitted_v7(&ticket.secret));
                let tools = worker::WorkerToolsV7::new(config);
                worker::serve_dialing_v7(dial, &claim, tools, timers.without_a_hub, stops_with).await
            }
        };
        endpoint.close().await;
        served.map_err(anyhow::Error::from)
    })?;
    drop(claim);
    served
}

struct LookingUp<'a> {
    endpoint: &'a WorkerEndpoint,
    file: Option<PathBuf>,
    told_of_another: AtomicBool,
}

impl LookingUp<'_> {
    async fn dial<T, F: Future<Output = Result<T, DialError>>>(
        &self,
        attempt: impl Fn() -> F,
    ) -> Result<T, DialFailed> {
        let once = || tokio::time::timeout(DIAL_WITHIN, attempt());
        let mut admitted = once().await;
        // Where the hub is now, at once, before the pause between dials. A refusal is final.
        if !matches!(admitted, Ok(Ok(_) | Err(DialError::Refused(_)))) && self.again() {
            admitted = once().await;
        }
        admitted.map_err(|_| DialFailed::Unreachable(format!("no answer within {DIAL_WITHIN:?}")))?.map_err(Into::into)
    }

    fn again(&self) -> bool {
        let Some(file) = &self.file else { return false };
        let address = match connection_iroh::address_file::read(file) {
            Ok(address) => address,
            Err(e) => {
                debug!(name: "hub.address_unread", error = %e, "Couldn't read where the hub is now");
                return false;
            }
        };
        match self.endpoint.moved_to(&address) {
            Ok(moved) => {
                if moved {
                    info!(name: "hub.moved", direct = ?address.direct, "The hub is somewhere else now, where it's dialed from now on");
                }
                moved
            }
            Err(e) => {
                if !self.told_of_another.swap(true, Ordering::Relaxed) {
                    warn!(name: "hub.address_of_another", error = %e, "The hub's address file names another hub, so it isn't dialed there");
                }
                false
            }
        }
    }
}

/// `on_stdin`, the ticket this read from its stdin, goes on the worker's stdin, which the same arguments have it
/// read from. Its stderr goes to `log`, which it logs to, so a worker that can't start says why there.
fn start_detached(on_stdin: Option<&WorkerTicket>, log: &Path) -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("finding this binary to start the worker with")?;
    let mut worker = process::Detached::new(&exe, &exe);
    worker
        .command()
        .args(std::env::args_os().skip(1).filter(|arg| arg != "--detach"))
        .stdin(if on_stdin.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stdout(std::process::Stdio::null())
        .stderr(crate::run::open_log(log)?);
    let mut started = worker.spawn().context("starting the worker")?;
    if let (Some(mut stdin), Some(ticket)) = (started.stdin.take(), on_stdin) {
        std::io::Write::write_all(&mut stdin, ticket.line_for_stdin().as_bytes())
            .context("giving the worker its ticket")?;
    }
    info!(name: "worker.detached", pid = started.id(), "Started the worker apart from what ran this");
    Ok(())
}

/// Closing a connection drops whatever the hub hasn't yet acknowledged, such as what agents said as they stopped, so
/// shutting this waits, up to [`HUB_HAS_IT_WITHIN`], until the hub has acknowledged all of it.
struct Holding {
    send: connection_iroh::SendStream,
    _connection: connection_iroh::Connection,
    acknowledged: Acknowledged,
}

enum Acknowledged {
    Finishing,
    Waiting(std::pin::Pin<Box<dyn Future<Output = ()> + Send>>),
    Done,
}

/// A hub that's there acknowledges within milliseconds, and one that's gone never does.
const HUB_HAS_IT_WITHIN: Duration = Duration::from_secs(5);

impl Holding {
    fn new(send: connection_iroh::SendStream, connection: connection_iroh::Connection) -> Self {
        Self { send, _connection: connection, acknowledged: Acknowledged::Finishing }
    }
}

impl tokio::io::AsyncWrite for Holding {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.send).poll_write(cx, buf).map_err(std::io::Error::from)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.send).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if matches!(self.acknowledged, Acknowledged::Finishing) {
            // Finishing a stream that's finished already, or that the hub stopped, leaves nothing to wait for.
            if self.send.finish().is_err() {
                self.acknowledged = Acknowledged::Done;
                return std::task::Poll::Ready(Ok(()));
            }
            let stopped = self.send.stopped();
            self.acknowledged = Acknowledged::Waiting(Box::pin(async move {
                let _ = tokio::time::timeout(HUB_HAS_IT_WITHIN, stopped).await;
            }));
        }
        if let Acknowledged::Waiting(acknowledged) = &mut self.acknowledged {
            std::task::ready!(acknowledged.as_mut().poll(cx));
            self.acknowledged = Acknowledged::Done;
        }
        std::task::Poll::Ready(Ok(()))
    }
}
