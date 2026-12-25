//! Restarting a chat's agent stops its run and starts another that resumes the conversation, as the next prompt to an
//! agent that has gone would, so the new run has the hub's tool servers as they are now, the chat's account and the
//! CLI that's installed.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{RunId, Session};
use tokio::sync::oneshot;

use super::super::LiveSession;
use super::super::letting_go::LettingGo;
use super::Outgoing;
use crate::error::internal;

impl LiveSession {
    /// Lets go of the run under the lock a launch holds while it starts the agent, as moving the chat to another
    /// account does, and then has the delivery task start the next run, in order with what it hands the agent, which
    /// may have started one first.
    pub(crate) async fn restart_agent(&self, run: RunId, force: bool) -> Result<Session, ApiError> {
        let slot = self.reserve()?;
        let hub = self.hub()?;
        {
            let _handing = self.handing.lock().await;
            let _starts = self.configuring.lock().await;
            let letting_go = self.deciding_restart(run, force).await?;
            if letting_go == LettingGo::Nothing {
                return hub.session_get(self.id.clone()).await;
            }
            self.observe(
                run,
                protocol::event::diagnostic::Report::RestartRequested {
                    initiator: protocol::event::diagnostic::Initiator::Person,
                },
            );
            self.let_go(letting_go).await?;
        }
        let (started, starting) = oneshot::channel();
        self.outgoing.push(Outgoing::StartAgain(slot, started));
        starting.await.map_err(|_| internal("the session has stopped"))??;
        hub.session_get(self.id.clone()).await
    }

    /// Under the lock events are recorded under, as [`LiveSession::letting_go`] says. A run that isn't the session's
    /// agent, as once it has been restarted, is left alone.
    async fn deciding_restart(&self, run: RunId, force: bool) -> Result<LettingGo, ApiError> {
        let _in_order = self.recording.lock().await;
        if self.state.lock().agent.is_none_or(|agent| agent.run != run) {
            return Ok(LettingGo::Nothing);
        }
        // A stop kept for when the machine can be reached would hold the restart until then.
        if self.worker_unreachable() {
            return Err(ApiError::new(ErrorCode::Conflict, "the agent's machine can't be reached"));
        }
        self.letting_go(run, force, "restarting the agent stops it, and it's at work")
    }

    /// Starts the agent whatever the chat waits on, unlike waking it, since a restart that cut a turn short leaves the
    /// queue held. A run started since the restart let go of the last run, as for a prompt, is the new run.
    pub(super) async fn start_again(&self) -> Result<(), ApiError> {
        if self.agent_running() {
            return Ok(());
        }
        if self.closed_since_asked() {
            return Err(ApiError::new(ErrorCode::Conflict, "this chat is closed"));
        }
        let Err(e) = self.ensure_agent().await else { return Ok(()) };
        self.record_start_failed(&e).await;
        Err(e)
    }
}
