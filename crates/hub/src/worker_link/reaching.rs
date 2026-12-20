use std::path::Path;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::InstanceId;
use providers::{Provider, ProviderError, WorkerLiveness};
use tokio::io::{AsyncRead, AsyncWrite};
use tracing::{debug, warn};

use super::carrier::Carrier;
use crate::child_process::{self, Spawned, Stderr};
use crate::error::provider_failed;
use crate::hub::{Asked, Hub, NextAsk};
use crate::incoming::{Dialed, Endpoint};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opening {
    /// What it sends goes to its sessions from the start.
    Started,
    /// What it sends is held until [`WorkerLink::release`], so the hub can say first which agent each session has, and
    /// what it sends again of what the earlier hub missed is taken for that agent's.
    LeftRunning,
}

pub(super) struct Reached {
    pub(super) carrier: Carrier,
    pub(super) reader: Box<dyn AsyncRead + Send + Unpin>,
    pub(super) writer: Box<dyn AsyncWrite + Send + Unpin>,
}

/// On failure nothing is left running that the hub started. One [`Opening::LeftRunning`] that doesn't dial in time
/// fails with `Unavailable`, leaving the workspace disconnected, or `Worker` if its provider says it's gone. A worker
/// with no `log` writes to the hub's stderr.
pub(super) async fn reach(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    log: Option<&Path>,
    opening: Opening,
) -> Result<Reached, ApiError> {
    // Not one left running, which goes on writing to the log it has.
    if opening == Opening::Started
        && let Some(log) = log
    {
        telemetry_sdk::move_aside_if_long(log);
    }
    let reached = match dialing(hub, provider, instance_id, opening).await? {
        // Boxed, since every future that can start a worker holds it, and binding an endpoint is a large one.
        Some(endpoint) => Box::pin(dialed(hub, provider, instance_id, endpoint, opening)).await,
        None => by_command(hub, provider, instance_id, log, opening).await,
    };
    if reached.is_err()
        && opening == Opening::Started
        && let Err(e) = provider.kill_worker(instance_id).await
    {
        warn!(
            name: "worker.unopened_unended",
            %instance_id,
            error = error_chain(&e),
            "Couldn't end a worker whose stream couldn't be opened"
        );
    }
    reached
}

/// `None` for one whose provider's workers don't dial, or one an earlier build left running, which has no ticket.
async fn dialing(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    opening: Opening,
) -> Result<Option<Endpoint>, ApiError> {
    let endpoint = Endpoint::dialed_by(provider.workers_reach());
    if opening == Opening::Started || endpoint.is_none() {
        return Ok(endpoint);
    }
    let id = instance_id.clone();
    let dials = hub.blocking(move |store| store.instance_dials(&id)).await?;
    Ok(endpoint.filter(|_| dials))
}

async fn dialed(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    endpoint: Endpoint,
    opening: Opening,
) -> Result<Reached, ApiError> {
    let within = match opening {
        Opening::Started => {
            let ticket = hub.incoming.worker_ticket(instance_id, endpoint).await?;
            let workers = hub.worker_builds();
            provider.start(instance_id, &workers, Some(&ticket)).await.map_err(|e| provider_failed(&e))?;
            provider.starts_or_stops_within()
        }
        Opening::LeftRunning => {
            hub.incoming.ensure_listening(endpoint).await?;
            hub.timers.before_serving
        }
    };
    let dialed = match opening {
        Opening::Started => hub.incoming.workers().take(instance_id, within).await,
        Opening::LeftRunning => dial_unless_gone(hub, provider, instance_id, within).await?,
    }
    .ok_or_else(|| didnt_dial(within, opening))?;
    Ok(Reached { carrier: dialed.carrier, reader: dialed.reader, writer: dialed.writer })
}

/// Where nothing yet says how long it's been disconnected, as for a hub that's starting. One that has just died can
/// still read as running for a moment, since the system lets go of its claim only as the last of its threads exits.
const ASK_AGAIN_EVERY: Duration = Duration::from_millis(250);

/// Fails as soon as its provider says it's gone, since waiting out `within` would hold up every client of a hub that's
/// starting. Anything else the provider answers is no reason to stop waiting: only proof is.
///
/// How often the provider is asked is the workspace's [`Disconnected`](crate::hub::Disconnected) entry's to say, or
/// every [`ASK_AGAIN_EVERY`] where there's none.
pub(crate) async fn dial_unless_gone(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    within: Duration,
) -> Result<Option<Dialed>, ApiError> {
    let gone = async {
        loop {
            let (entry, due) = match hub.disconnected.next_ask(instance_id) {
                Some(NextAsk::Never) => break,
                Some(NextAsk::In(wait)) => (true, wait),
                Some(NextAsk::Now) => (true, Duration::ZERO),
                None => (false, Duration::ZERO),
            };
            if !due.is_zero() {
                pause(due).await;
            }
            match tokio::time::timeout(within, provider.worker_state(instance_id)).await {
                Ok(Ok(WorkerLiveness::Gone)) => return,
                Ok(Ok(state)) => {
                    debug!(name: "worker.state", %instance_id, ?state, "A worker that isn't connected isn't gone");
                }
                // A provider that can't say, which is most of them.
                Ok(Err(ProviderError::Unsupported(_))) => {
                    hub.disconnected.asked(instance_id, Asked::CannotSay);
                    break;
                }
                Ok(Err(ProviderError::Answered(e))) if e.code == ErrorCode::Unsupported => {
                    hub.disconnected.asked(instance_id, Asked::CannotSay);
                    break;
                }
                Ok(Err(e)) => {
                    debug!(
                        name: "worker.state_unasked",
                        %instance_id,
                        error = error_chain(&e),
                        "Couldn't ask whether a worker that isn't connected is running"
                    );
                }
                Err(_) => {}
            }
            hub.disconnected.asked(instance_id, Asked::Said);
            if !entry {
                pause(ASK_AGAIN_EVERY).await;
            }
        }
        std::future::pending::<()>().await;
    };
    tokio::select! {
        dialed = hub.incoming.workers().take(instance_id, within) => Ok(dialed),
        () = gone => Err(ApiError::new(ErrorCode::Worker, "the worker that isn't connected is gone")),
    }
}

#[expect(clippy::disallowed_methods, reason = "the pace a provider is asked again at, until the worker dials")]
async fn pause(pause: Duration) {
    tokio::time::sleep(pause).await;
}

/// One an earlier hub left that doesn't is unavailable rather than failed, since it may still be running.
fn didnt_dial(within: Duration, opening: Opening) -> ApiError {
    let code = match opening {
        Opening::Started => ErrorCode::Worker,
        Opening::LeftRunning => ErrorCode::Unavailable,
    };
    ApiError::new(code, format!("the worker didn't dial the hub within {within:?}"))
}

async fn by_command(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    log: Option<&Path>,
    opening: Opening,
) -> Result<Reached, ApiError> {
    let before_serving = hub.timers.before_serving;
    let command = match opening {
        Opening::Started => {
            provider.start(instance_id, &hub.worker_builds(), None).await.map_err(|e| provider_failed(&e))?;
            provider.connect(instance_id).await.map_err(|e| provider_failed(&e))
        }
        Opening::LeftRunning => match tokio::time::timeout(before_serving, provider.connect(instance_id)).await {
            Ok(command) => command.map_err(|e| provider_failed(&e)),
            Err(_) => Err(ApiError::new(
                ErrorCode::Worker,
                format!("the provider didn't say how to reach the worker within {before_serving:?}"),
            )),
        },
    }?;
    let Spawned { process, reader, writer } = child_process::spawn(
        &command.program,
        &command.args,
        &command.env,
        &hub.machine,
        log.map_or(Stderr::Hubs, Stderr::Log),
    )
    .map_err(|e| ApiError::new(ErrorCode::Worker, e.to_string()))?;
    Ok(Reached { carrier: Carrier::Command(process), reader, writer })
}
