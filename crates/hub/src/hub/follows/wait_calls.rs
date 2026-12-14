use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowId, FollowOf, PullRequestFollow, Session, SessionId, ToolUseId, WorkspaceId,
};
use protocol::worker::WaitAnswer;
use tracing::{error, info, warn};

use super::super::Hub;

/// Well within the minute a worker waits for its hub to answer an ask, so a follow is never recorded after the agent
/// that asked for it has stopped waiting to hear of it, which would leave it for nobody.
pub(super) const START_WITHIN: Duration = Duration::from_secs(40);

impl Hub {
    pub(crate) async fn started_by(
        &self,
        session_id: &SessionId,
        call: Option<&ToolUseId>,
    ) -> Result<Option<Follow>, ApiError> {
        let Some(call) = call.cloned() else { return Ok(None) };
        let session_id = session_id.clone();
        self.blocking(move |store| store.follow_of_call(&session_id, &call)).await
    }

    /// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
    pub(crate) async fn wait_of(&self, session_id: &SessionId, id: FollowId) -> Result<WaitAnswer, ApiError> {
        let follow = self.own_follow(session_id, id).await?;
        self.with_pull_request(follow).await
    }

    /// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
    pub(crate) async fn cancel_wait(&self, session_id: &SessionId, id: FollowId) -> Result<WaitAnswer, ApiError> {
        let follow = self.end_own_follow(session_id, id).await?;
        self.with_pull_request(follow).await
    }

    /// As its agent asks, which is told nothing of it. One that has ended stays as it ended.
    pub(super) async fn end_own_follow(&self, session_id: &SessionId, id: FollowId) -> Result<Follow, ApiError> {
        let follow = self.own_follow(session_id, id).await?;
        if follow.ended.is_some() {
            return Ok(follow);
        }
        let (id, ended) = (follow.id.clone(), FollowEnded { at_ms: self.now_ms(), how: FollowEnd::Cancelled });
        match self.blocking(move |store| store.end_follow(&id, ended)).await? {
            Some(cancelled) => {
                info!(name: "wait.cancelled", wait = %cancelled.id, "An agent cancelled its wait");
                self.wait_reads_settled().await;
                self.announce_chat_of(&cancelled).await;
                self.work_changed();
                self.own_follow(session_id, cancelled.id).await
            }
            // A read ended it meanwhile.
            None => self.own_follow(session_id, follow.id).await,
        }
    }

    pub(crate) async fn session_call_off_wait(
        self: &Arc<Self>,
        id: SessionId,
        follow: FollowId,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.call_off_follow(follow).await
    }

    /// Calls off every follow of the workspace, so none ending meanwhile starts an agent in a worktree that's about to
    /// go.
    pub(crate) async fn call_off_follows_of(&self, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        let (id, at_ms) = (workspace_id.clone(), self.now_ms());
        let called_off = self.blocking(move |store| store.call_off_workspace_follows(&id, at_ms)).await?;
        self.wait_reads_settled().await;
        if !called_off.is_empty() {
            self.work_changed();
        }
        for follow in called_off {
            info!(
                name: "wait.called_off_by_archive",
                wait = %follow.id,
                workspace_id = %workspace_id,
                "Archiving its workspace called off a wait"
            );
            self.announce_chat_of(&follow).await;
        }
        Ok(())
    }

    pub(super) async fn own_follow(&self, session_id: &SessionId, id: FollowId) -> Result<Follow, ApiError> {
        let follow = self.blocking(move |store| store.follow(&id)).await?;
        if follow.session_id != *session_id {
            return Err(ApiError::new(ErrorCode::NotFound, format!("this chat has no wait {}", follow.id)));
        }
        Ok(follow)
    }

    /// Starts `follow`, or finds the one an earlier try of the same call started, and tells clients of its chat.
    pub(in crate::hub) async fn start_follow_told(&self, follow: Follow) -> Result<Follow, ApiError> {
        let follow = self.start_follow(follow).await?;
        self.announce_chat_of(&follow).await;
        Ok(follow)
    }

    pub(in crate::hub) async fn announce_chat_of(&self, follow: &Follow) {
        self.announce_follows(&follow.session_id).await;
    }

    pub(in crate::hub) async fn announce_follows(&self, id: &SessionId) {
        if let Err(e) = self.announce_session(id.clone()).await {
            error!(
                name: "follow.change_untold",
                session_id = %id,
                error = %e,
                "Couldn't announce a change to a chat's follows"
            );
        }
    }

    pub(super) async fn with_pull_request(&self, follow: Follow) -> Result<WaitAnswer, ApiError> {
        let follow = self.as_read(follow);
        let pull_request = match &follow.of {
            FollowOf::PullRequests(PullRequestFollow { watch: None, .. }) => {
                self.known_of(&self.workspace(&follow.workspace_id).await?).and_then(|found| found.pull_request)
            }
            FollowOf::PullRequests(PullRequestFollow { watch: Some(_), .. })
            | FollowOf::Start { .. }
            | FollowOf::Chat { .. }
            | FollowOf::Unknown => None,
        };
        Ok(WaitAnswer { wait: follow, pull_request })
    }

    /// The worker that read the pull request is kept for it, rather than stopped as one started only for a read is,
    /// since the agent can only pick its task up again where its tools were. *Unconfirmed:* without asking. Only for a
    /// follow told by its task, since the agent of one told through the queue hears it in a prompt.
    pub(super) async fn wake_for(self: &Arc<Self>, follow: &Follow) {
        let _kept = self.existing_worker(&follow.workspace_id);
        match self.live_session(&follow.session_id).await {
            Ok(session) => session.wake_agent(),
            Err(e) => {
                warn!(
                    name: "wait.agent_not_woken",
                    session_id = %follow.session_id,
                    error = e.message,
                    "Couldn't wake the agent whose wait ended"
                );
            }
        }
    }
}
