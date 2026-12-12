//! A follow told through its chat's queue, as a worker asks for its agent.

use protocol::worker::{FollowAnswer, StartFollow, StopFollow};

use super::{ApiError, Arc, Asked, Hub, SessionId, Told, ToldBy, WorkspaceId, remote_rules};

impl Hub {
    /// Answers with the follow it started, saying the problems its pull requests have already, or with the one an
    /// earlier ask with the same key started.
    pub(crate) async fn start_queue_follow(
        self: &Arc<Self>,
        id: &WorkspaceId,
        session_id: SessionId,
        asked: StartFollow,
    ) -> Result<FollowAnswer, ApiError> {
        let StartFollow { pull_requests, until, timeout_seconds, call, key } = asked;
        let (session, earlier) = (session_id.clone(), key.clone());
        if let Some(started) = self.blocking(move |store| store.follow_of_key(&session, &earlier)).await? {
            let follow = self.as_read(started);
            return Ok(FollowAnswer { already: remote_rules::already(&follow), follow });
        }
        let asked = Asked { pull_requests, until, timeout_seconds, call };
        let (mut follow, snapshot) = self.new_follow(id, session_id, asked, ToldBy::Queue).await?;
        let (at_ms, mut told) = (follow.started_at_ms, Told::default());
        remote_rules::start_told(&mut follow, &mut told, &snapshot, at_ms);
        let follow = self.start_follow_told(follow, told, Some(key)).await?;
        Ok(FollowAnswer { already: remote_rules::already(&follow), follow })
    }

    /// Ends one of the chat's follows, telling its agent nothing, since it asked.
    pub(crate) async fn stop_follow(
        &self,
        session_id: &SessionId,
        asked: StopFollow,
    ) -> Result<FollowAnswer, ApiError> {
        let follow = self.end_own_follow(session_id, asked.follow).await?;
        Ok(FollowAnswer { follow: self.as_read(follow), already: Vec::new() })
    }
}
