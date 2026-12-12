use super::{
    ApiError, Arc, Duration, ErrorCode, Follow, FollowEnd, FollowEnded, FollowUntil, GitHubRepository, HashSet, Hub,
    PullRequestNumber, PullRequestWaitUntil, PullRequestWatch, PullRequestsSnapshot, ReadPullRequests, START_WITHIN,
    SessionId, StartPullRequestWait, WaitAnswer, WorkspaceId, new_id, remote_rules,
};

impl Hub {
    pub(crate) async fn remote_for_agent(
        self: &Arc<Self>,
        id: &WorkspaceId,
        asked: ReadPullRequests,
    ) -> Result<PullRequestsSnapshot, ApiError> {
        let read = self.read_remote_for_agent(id, asked.pull_requests);
        let (snapshot, _held) = tokio::time::timeout(START_WITHIN, read).await.map_err(|_| too_long())??;
        self.observe_remote_follows(id, &snapshot).await;
        Ok(snapshot)
    }

    pub(crate) async fn start_remote_wait(
        self: &Arc<Self>,
        id: &WorkspaceId,
        session_id: SessionId,
        asked: StartPullRequestWait,
    ) -> Result<WaitAnswer, ApiError> {
        if let Some(started) = self.started_by(&session_id, asked.call.as_ref()).await? {
            return self.with_pull_request(started).await;
        }
        let timeout_ms = timeout_ms(asked.timeout_seconds)?;
        let read = self.read_remote_for_agent(id, asked.pull_requests.clone());
        let (snapshot, _held) = tokio::time::timeout(START_WITHIN, read).await.map_err(|_| too_long())??;
        self.observe_remote_follows(id, &snapshot).await;
        let at_ms = self.now_ms();
        let deadline_at_ms = timeout_ms
            .map(|ms| {
                at_ms
                    .checked_add(ms)
                    .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "timeout_seconds is too large"))
            })
            .transpose()?;
        let number = asked
            .pull_requests
            .numbers()
            .first()
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "no pull requests"))?
            .get();
        let until = match asked.until {
            PullRequestWaitUntil::RequiredChecks => FollowUntil::RequiredChecks,
            PullRequestWaitUntil::AllChecks => FollowUntil::AllChecks,
            PullRequestWaitUntil::Merged => FollowUntil::Merged,
        };
        let mut follow = Follow {
            id: new_id().into(),
            session_id,
            workspace_id: id.clone(),
            number,
            call: asked.call,
            until,
            started_at_ms: at_ms,
            ended: None,
            watch: Some(Box::new(PullRequestWatch {
                requested: asked.pull_requests,
                baseline: remote_rules::baseline(&snapshot),
                snapshot: snapshot.clone(),
                deadline_at_ms,
                read_error: None,
                last_attempt_at_ms: at_ms,
                affected: Vec::new(),
            })),
        };
        remote_rules::judge(&mut follow, at_ms);
        let follow = self.start_follow_told(follow).await?;
        self.with_pull_request(follow).await
    }

    pub(in crate::hub) async fn observe_remote_follows(
        self: &Arc<Self>,
        id: &WorkspaceId,
        snapshot: &PullRequestsSnapshot,
    ) {
        let (kept, at_ms) = (self.as_kept(snapshot), self.now_ms());
        let changed = self
            .judge_follows(id, move |follow| {
                remote_rules::expire(follow, at_ms);
                remote_rules::observe(follow, &kept, at_ms);
            })
            .await;
        self.announce_remote_changes(changed).await;
    }

    /// Notes that reading failed with `error` on the follows watching any of `affected`, or every pull request when
    /// it's empty. An error that may pass leaves them waiting, and one that says they're gone ends them.
    pub(in crate::hub) async fn remote_follows_failed(
        self: &Arc<Self>,
        id: &WorkspaceId,
        repository: Option<&GitHubRepository>,
        error: &ApiError,
        affected: &[PullRequestNumber],
    ) {
        let affected = affected.to_vec();
        let (repository, error, at_ms) = (repository.cloned(), error.clone(), self.now_ms());
        let changed = self
            .judge_follows(id, move |follow| {
                remote_rules::expire(follow, at_ms);
                if follow.ended.is_some() {
                    return;
                }
                let Some(watch) = &mut follow.watch else { return };
                if repository.as_ref().is_some_and(|repository| watch.snapshot.repository != *repository) {
                    return;
                }
                // Those it watches, which are those it was asked for while it has read none, as after an update
                // emptied what an older hub kept.
                let watched = watch.numbers();
                let ours: Vec<_> = affected.iter().copied().filter(|number| watched.contains(number)).collect();
                if !affected.is_empty() && ours.is_empty() {
                    return;
                }
                watch.read_error = Some(error.message.clone());
                watch.last_attempt_at_ms = at_ms;
                if matches!(error.code, ErrorCode::Unavailable | ErrorCode::Unsupported | ErrorCode::NotFound) {
                    watch.affected = ours;
                    follow.ended = Some(FollowEnded { at_ms, how: FollowEnd::Unavailable });
                }
            })
            .await;
        self.announce_remote_changes(changed).await;
    }

    async fn announce_remote_changes(self: &Arc<Self>, follows: Vec<Follow>) {
        let mut announced = HashSet::new();
        let mut woken = HashSet::new();
        for follow in follows.iter().filter(|follow| follow.ended.is_some()) {
            if announced.insert(follow.session_id.clone()) {
                self.announce_chat_of(follow).await;
            }
            if woken.insert(follow.session_id.clone()) {
                self.wake_for(follow).await;
            }
        }
    }

    /// Separate from GitHub reads so a stuck network call or a spent limit cannot postpone a deadline.
    #[expect(clippy::disallowed_methods, reason = "how often follows are looked at for any past its deadline")]
    pub(crate) async fn watch_follow_deadlines(self: Arc<Self>) {
        loop {
            let at_ms = self.now_ms();
            let changed = self.blocking(move |store| store.expire_remote_follows(at_ms)).await;
            if let Ok(follows) = changed
                && !follows.is_empty()
            {
                self.wait_reads_settled().await;
                self.announce_remote_changes(follows).await;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

fn too_long() -> ApiError {
    ApiError::new(ErrorCode::Unavailable, "the pull requests couldn't be read before the tool's startup deadline")
}

fn timeout_ms(seconds: Option<u64>) -> Result<Option<i64>, ApiError> {
    seconds
        .map(|seconds| {
            if seconds == 0 {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "timeout_seconds must be positive"));
            }
            seconds
                .checked_mul(1000)
                .and_then(|ms| i64::try_from(ms).ok())
                .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "timeout_seconds is too large"))
        })
        .transpose()
}
