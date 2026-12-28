use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::InstanceId;
use providers::{Provider, ProviderError, WorkerLiveness};
use tracing::debug;

use crate::hub::{Asked, Hub, NextAsk};

/// Where nothing yet says how long it's been disconnected, as for a hub that's starting. One that has just died can
/// still read as running for a moment, since the system lets go of its claim only as the last of its threads exits.
const ASK_AGAIN_EVERY: Duration = Duration::from_millis(250);

/// Waits for `dialed`, and fails only as its provider says it's gone, since waiting out `within` would hold up every
/// client of a hub that's starting. Anything else the provider answers is no reason to stop waiting: only proof is.
///
/// How often the provider is asked is the workspace's [`Disconnected`](crate::hub::Disconnected) entry's to say, or
/// every [`ASK_AGAIN_EVERY`] where there's none.
pub(crate) async fn dial_unless_gone<T>(
    hub: &Hub,
    provider: &dyn Provider,
    instance_id: &InstanceId,
    within: Duration,
    dialed: impl Future<Output = Option<T>>,
) -> Result<Option<T>, ApiError> {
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
        // First, so one that has dialed already is taken whatever its provider says.
        biased;
        dialed = dialed => Ok(dialed),
        () = gone => Err(ApiError::new(ErrorCode::Worker, "the worker that isn't connected is gone")),
    }
}

#[expect(clippy::disallowed_methods, reason = "the pace a provider is asked again at, until the worker dials")]
async fn pause(pause: Duration) {
    tokio::time::sleep(pause).await;
}
