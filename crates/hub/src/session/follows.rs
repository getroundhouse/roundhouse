use protocol::capability::turns::OwnTurn;
use protocol::client::ApiError;
use protocol::event::{EventBody, TaskKind};
use protocol::model::{EndedWait, FollowId, Session, ToldBy};
use tokio::sync::MutexGuard;
use tracing::{info, warn};

use super::{LiveSession, Origin};

impl LiveSession {
    /// For a follow told by its task, a running CLI hears as it next asks after its task, and takes a turn to tell the
    /// agent. With no agent running, its waits are taken off the list here, and the agent hears once it next starts,
    /// since its CLI lists the task again then. One told through the queue tells the agent so at its next chance.
    pub(crate) async fn call_off_follow(&self, follow: FollowId) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let told = {
            let starts = self.configuring.lock().await;
            let (id, at_ms) = (self.id.clone(), hub.now_ms());
            let called_off = hub.blocking(move |store| store.call_off_session_follow(&id, &follow, at_ms)).await?;
            if let Some(follow) = &called_off {
                info!(name: "wait.called_off", wait = %follow.id, session_id = %self.id, "The person called off a wait");
                hub.wait_reads_settled().await;
                hub.work_changed();
            }
            self.unlist_waits_holding(&starts).await?;
            called_off.is_some_and(|follow| follow.told_by == ToldBy::Queue)
        };
        if told {
            self.send_the_hubs_soon();
        }
        self.announce(&hub).await
    }

    /// Takes the waits off the list of the agent's tasks, so the chat is left idle if they were all it had there,
    /// rather than at work, keeping the machine awake, until the next hub starts. Not while the hub has a follow told
    /// by its task open, which they may be the CLI's copy of, since the list has its own IDs for them.
    pub(crate) async fn unlist_waits(&self) -> Result<(), ApiError> {
        let starts = self.configuring.lock().await;
        self.unlist_waits_holding(&starts).await
    }

    /// Holding `configuring`, so no agent starts meanwhile.
    pub(super) async fn unlist_waits_holding(&self, _starts: &MutexGuard<'_, ()>) -> Result<(), ApiError> {
        let listed = self.state.lock().progress.background_tasks.clone();
        let left: Vec<_> = listed.iter().filter(|task| task.kind != TaskKind::Wait).cloned().collect();
        if self.agent_running() || left.len() == listed.len() {
            return Ok(());
        }
        let (hub, id) = (self.hub()?, self.id.clone());
        let follows = hub.blocking(move |store| store.get_session(&id)).await?.session.follows;
        if !follows.iter().any(|follow| follow.told_by.is_task()) {
            self.record(Origin::Hub, EventBody::AgentTasks { tasks: left, stopped: Vec::new() }, None).await?;
        }
        Ok(())
    }

    /// The agent heard only the tool's answer, and the hub's record says what the follow watched and how it ended, so
    /// what the agent said of any wait is dropped. A wait whose follow the hub can't read is left without.
    pub(super) async fn with_waits(&self, mut body: EventBody) -> EventBody {
        let EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) = &mut body else { return body };
        let hub = self.hub().ok();
        for ended in ended.iter_mut() {
            ended.wait = None;
            let (Some(hub), TaskKind::Wait) = (&hub, ended.task.kind) else { continue };
            match hub.started_by(&self.id, ended.task.call.as_ref()).await {
                Ok(follow) => ended.wait = follow.as_ref().map(EndedWait::from),
                Err(e) => {
                    warn!(
                        name: "wait.ended_unread",
                        session_id = %self.id,
                        error = %e,
                        "Couldn't read a wait the agent heard had ended"
                    );
                }
            }
        }
        body
    }
}
