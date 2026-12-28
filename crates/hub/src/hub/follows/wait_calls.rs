use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowId, FollowOf, PullRequestFollow, Session, SessionId};
use protocol::worker::WaitAnswer;
use tracing::{error, info};

use super::super::Hub;

/// Well within the minute a worker waits for its hub to answer an ask, so a follow is never recorded after the agent
/// that asked for it has stopped waiting to hear of it, which would leave it for nobody.
pub(super) const START_WITHIN: Duration = Duration::from_secs(40);

impl Hub {
    /// How a wait its agent's CLI still lists as an MCP task stands. Only an older Roundhouse started those.
    pub(crate) async fn wait_of(&self, session_id: &SessionId, id: FollowId) -> Result<WaitAnswer, ApiError> {
        let follow = self.own_follow(session_id, id).await?;
        self.with_pull_request(follow).await
    }

    /// As [`Hub::wait_of`], for a CLI that stops the task.
    pub(crate) async fn cancel_wait(
        self: &Arc<Self>,
        session_id: &SessionId,
        id: FollowId,
    ) -> Result<WaitAnswer, ApiError> {
        let follow = self.end_own_follow(session_id, id).await?;
        self.with_pull_request(follow).await
    }

    /// As its agent asks. One that has ended stays as it ended.
    pub(super) async fn end_own_follow(
        self: &Arc<Self>,
        session_id: &SessionId,
        id: FollowId,
    ) -> Result<Follow, ApiError> {
        let follow = self.own_follow(session_id, id).await?;
        if follow.ended.is_none() {
            self.call_off(session_id, &follow.id, FollowEnd::Cancelled).await?;
        }
        self.own_follow(session_id, follow.id).await
    }

    /// The person's Stop on one follow tells the agent and leaves its other work alone.
    pub(crate) async fn session_call_off_wait(
        self: &Arc<Self>,
        id: SessionId,
        follow: FollowId,
    ) -> Result<Session, ApiError> {
        self.call_off(&id, &follow, FollowEnd::CalledOffByPerson).await?;
        self.session_get(id).await
    }

    /// Does nothing if it has ended already, or isn't the chat's.
    async fn call_off(self: &Arc<Self>, chat: &SessionId, follow: &FollowId, how: FollowEnd) -> Result<(), ApiError> {
        let (id, asked, ended) = (chat.clone(), follow.clone(), FollowEnded { at_ms: self.now_ms(), how });
        self.judging(move |store| {
            let judged = store.end_follow(&id, &asked, ended)?;
            if !judged.changed.is_empty() {
                info!(name: "wait.called_off", wait = %asked, how = ?how, "A chat's wait was called off");
            }
            Ok(((), judged))
        })
        .await
    }

    pub(super) async fn own_follow(&self, session_id: &SessionId, id: FollowId) -> Result<Follow, ApiError> {
        let follow = self.blocking(move |store| store.follow(&id)).await?;
        if follow.session_id != *session_id {
            return Err(ApiError::new(ErrorCode::NotFound, format!("this chat has no wait {}", follow.id)));
        }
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
}
