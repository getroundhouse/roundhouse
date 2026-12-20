//! A follow told through its chat's queue, as a worker asks for its agent.

use protocol::model::{AskKey, Follow, FollowUntil, PullRequestsSnapshot};
use protocol::worker::{FollowAnswer, StartFollow, StopFollow};

use super::{ApiError, Arc, Asked, Hub, SessionId, Told, ToldBy, WorkspaceId, remote_rules};
use crate::store::FollowAsked;

impl Hub {
    /// Answers with the follow it started, or with the chat's open follow of the same pull requests, which takes the
    /// ask's `until` and timeout, saying the problems its pull requests have already. Or with the one an earlier ask
    /// with the same key started or changed.
    pub(crate) async fn start_queue_follow(
        self: &Arc<Self>,
        id: &WorkspaceId,
        session_id: SessionId,
        asked: StartFollow,
    ) -> Result<FollowAnswer, ApiError> {
        let StartFollow { pull_requests, until, timeout_seconds, call, key } = asked;
        let (session, asked_with) = (session_id.clone(), key.clone());
        if let Some(started) = self.blocking(move |store| store.follow_of_key(&session, &asked_with)).await? {
            return Ok(answer(self.as_read(started), None));
        }
        let asked = Asked { pull_requests, until, timeout_seconds, call };
        let (follow, snapshot) = self.new_follow(id, session_id, asked, ToldBy::Queue).await?;
        let (follow, earlier) = self.follow_asked(follow, snapshot, key).await?;
        Ok(answer(follow, earlier))
    }

    pub(in crate::hub) async fn replay_follow(&self, id: protocol::model::FollowId) -> Result<FollowAnswer, ApiError> {
        let follow = self.blocking(move |store| store.follow(&id)).await?;
        Ok(answer(self.as_read(follow), None))
    }

    /// Ends one of the chat's follows, telling its agent nothing, since it asked.
    pub(crate) async fn stop_follow(
        &self,
        session_id: &SessionId,
        asked: StopFollow,
    ) -> Result<FollowAnswer, ApiError> {
        let follow = self.end_own_follow(session_id, asked.follow).await?;
        Ok(FollowAnswer { follow: self.as_read(follow), already: Vec::new(), earlier: None })
    }

    /// Starts `follow`, knowing what its pull requests have as `snapshot` says, or changes the chat's open follow of
    /// the same pull requests to it, and tells clients of the chat. Returns it as it read them, with the `until` a
    /// changed one had. Under the lock a judging takes, since changing a follow judges it.
    async fn follow_asked(
        self: &Arc<Self>,
        follow: Follow,
        snapshot: PullRequestsSnapshot,
        key: AskKey,
    ) -> Result<(Follow, Option<FollowUntil>), ApiError> {
        let at_ms = follow.started_at_ms;
        let start =
            move |follow: &mut Follow, told: &mut Told| remote_rules::start_told(follow, told, &snapshot, at_ms);
        let judging = self.follows_judged.lock().await;
        let (follow, earlier) = match self.committing(move |store| store.follow_asked(&follow, &key, start)).await? {
            // Asked again while the first ask was being answered.
            FollowAsked::Again(found) => return Ok((self.as_read(found), None)),
            FollowAsked::Started(follow) => (follow, None),
            FollowAsked::Changed { follow, earlier } => (follow, Some(earlier)),
        };
        self.keep_wait_read(&follow).await;
        drop(judging);
        // An open follow told through the queue is work that goes on with no agent running, and this one may have
        // started or ended.
        self.work_changed();
        self.announce_chat_of(&follow).await;
        Ok((follow, earlier))
    }
}

fn answer(follow: Follow, earlier: Option<FollowUntil>) -> FollowAnswer {
    FollowAnswer { already: remote_rules::already(&follow), follow, earlier }
}
