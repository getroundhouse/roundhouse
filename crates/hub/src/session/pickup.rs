//! In case the agent never picks up again by itself, as a CLI that changed might not, the hub takes it to be idle after
//! a while, so the session isn't left at work, keeping the machine awake. A hub that carries on with an agent the last
//! hub was waiting on waits too.

use protocol::client::{ApiError, ErrorCode};
use protocol::event::{AgentRunState, EventBody};
use tracing::{error, warn};

use super::{Item, LiveSession, LiveState, Origin};

impl LiveSession {
    /// A wait begun since has a timer of its own.
    #[expect(
        clippy::disallowed_methods,
        reason = "how long an agent has to pick up again after its work in the background before it's taken to be idle"
    )]
    pub(super) fn wait_for_pickup(&self) {
        let wait = {
            let mut state = self.state.lock();
            state.pickup_waits += 1;
            state.pickup_waits
        };
        let (ingest, within) = (self.ingest.clone(), self.picks_up_within);
        tokio::spawn(async move {
            tokio::time::sleep(within).await;
            let _ = ingest.send(Item::PickupDue { wait }).await;
        });
    }

    /// Records the agent as idle once it hasn't picked up again in time, unless the session has stopped waiting. A
    /// prompt the agent has yet to take holds it off, but only for as long again, since the agent may drop the prompt
    /// instead.
    pub(super) async fn no_pickup(&self, wait: u64) {
        let idle = EventBody::AgentState { state: AgentRunState::Idle };
        let mut held_off = false;
        let ended = |state: &LiveState| {
            let progress = &state.progress;
            let waiting = state.pickup_waits == wait && progress.waits_for_pickup();
            held_off = waiting && progress.queue.idle_is_stale();
            (!waiting || held_off).then(|| ApiError::new(ErrorCode::Conflict, "the agent has said something since"))
        };
        match self.record_unless(Origin::Hub, idle, None, ended).await {
            Ok(_) => {
                warn!(
                    name: "session.not_picked_up",
                    session_id = %self.id,
                    "The agent didn't pick up again by itself after its work in the background"
                );
            }
            Err(e) if e.code == ErrorCode::Conflict => {
                if held_off {
                    self.wait_for_pickup();
                }
            }
            Err(e) => {
                error!(
                    name: "session.idle_unrecorded",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't record the agent as idle"
                );
            }
        }
    }
}
