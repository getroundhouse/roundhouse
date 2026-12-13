use super::{
    ApiError, Arc, Duration, ErrorCode, Follow, FollowEnd, FollowEnded, FollowOf, FollowUntil, GitHubRepository, Hub,
    PullRequestFollow, PullRequestSelection, PullRequestWaitUntil, PullRequestWatch, PullRequestsSnapshot,
    ReadPullRequests, START_WITHIN, SessionId, StartPullRequestWait, ToldBy, ToolUseId, Unread, WaitAnswer,
    WorkspaceId, new_id, remote_rules,
};

/// What an agent asks to follow, however it asks.
pub(super) struct Asked {
    pub(super) pull_requests: PullRequestSelection,
    pub(super) until: PullRequestWaitUntil,
    pub(super) timeout_seconds: Option<u64>,
    pub(super) call: Option<ToolUseId>,
}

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

    /// Starts a follow told by its task.
    ///
    /// Goes at worker protocol 8: a worker of protocol 6 from before follows asks it.
    pub(crate) async fn start_remote_wait(
        self: &Arc<Self>,
        id: &WorkspaceId,
        session_id: SessionId,
        asked: StartPullRequestWait,
    ) -> Result<WaitAnswer, ApiError> {
        if let Some(started) = self.started_by(&session_id, asked.call.as_ref()).await? {
            return self.with_pull_request(started).await;
        }
        let StartPullRequestWait { pull_requests, until, timeout_seconds, call } = asked;
        let asked = Asked { pull_requests, until, timeout_seconds, call };
        let (mut follow, _) = self.new_follow(id, session_id, asked, ToldBy::Task).await?;
        let at_ms = follow.started_at_ms;
        remote_rules::judge(&mut follow, at_ms);
        let follow = self.start_follow_told(follow).await?;
        self.with_pull_request(follow).await
    }

    /// A follow of what was asked, as just read, before it's judged.
    pub(super) async fn new_follow(
        self: &Arc<Self>,
        id: &WorkspaceId,
        session_id: SessionId,
        asked: Asked,
        told_by: ToldBy,
    ) -> Result<(Follow, PullRequestsSnapshot), ApiError> {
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
        let watch = PullRequestWatch {
            requested: asked.pull_requests,
            // What a follow told by its task tells news from. One told through the queue keeps what it has told.
            baseline: if told_by == ToldBy::Task { remote_rules::baseline(&snapshot) } else { Vec::new() },
            snapshot: snapshot.clone(),
            deadline_at_ms,
            read_error: None,
            last_attempt_at_ms: at_ms,
            affected: Vec::new(),
        };
        let follow = Follow {
            id: new_id().into(),
            session_id,
            workspace_id: id.clone(),
            call: asked.call,
            started_at_ms: at_ms,
            ended: None,
            told_by,
            of: FollowOf::PullRequests(PullRequestFollow { number, until, watch: Some(Box::new(watch)) }),
        };
        Ok((follow, snapshot))
    }

    pub(in crate::hub) async fn observe_remote_follows(
        self: &Arc<Self>,
        id: &WorkspaceId,
        snapshot: &PullRequestsSnapshot,
    ) {
        let (kept, at_ms) = (self.as_kept(snapshot), self.now_ms());
        let judged = self
            .judge_follows(id, move |follow, told| match follow.told_by {
                // Goes at worker protocol 8: a worker of protocol 6 from before follows starts one.
                ToldBy::Task => {
                    remote_rules::expired(follow, at_ms);
                    remote_rules::observe(follow, &kept, at_ms);
                    Vec::new()
                }
                ToldBy::Queue => remote_rules::follow_on(follow, told, &kept, at_ms),
                // A newer hub's, which this one can't judge, and only its deadline ends.
                ToldBy::Unknown => remote_rules::expired(follow, at_ms).into_iter().collect(),
            })
            .await;
        self.after_judging(judged).await;
    }

    /// Notes that a read failed, as `unread` says, on the follows watching any of the pull requests it affected, or
    /// every pull request when it names none. An error that may pass leaves them waiting, and one that says they're
    /// gone ends them. One told through the queue tells an error that may pass once, and goes on.
    pub(in crate::hub) async fn remote_follows_failed(
        self: &Arc<Self>,
        id: &WorkspaceId,
        repository: Option<&GitHubRepository>,
        Unread { error, about, affected }: Unread,
    ) {
        let (repository, at_ms) = (repository.cloned(), self.now_ms());
        let judged = self
            .judge_follows(id, move |follow, told| {
                if let Some(timed_out) = remote_rules::expired(follow, at_ms) {
                    return vec![timed_out];
                }
                let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of else {
                    return Vec::new();
                };
                if repository.as_ref().is_some_and(|repository| watch.snapshot.repository != *repository) {
                    return Vec::new();
                }
                // Those it watches, which are those it was asked for while it has read none, as after an update
                // emptied what an older hub kept.
                let watched = watch.numbers();
                let ours: Vec<_> = affected.iter().copied().filter(|number| watched.contains(number)).collect();
                if !affected.is_empty() && ours.is_empty() {
                    return Vec::new();
                }
                watch.read_error = Some(error.message.clone());
                watch.last_attempt_at_ms = at_ms;
                match follow.told_by {
                    // Goes at worker protocol 8: a worker of protocol 6 from before follows starts one.
                    ToldBy::Task => {
                        if matches!(error.code, ErrorCode::Unavailable | ErrorCode::Unsupported | ErrorCode::NotFound) {
                            watch.affected = ours;
                            follow.ended = Some(FollowEnded { at_ms, how: FollowEnd::Unavailable });
                        }
                        Vec::new()
                    }
                    ToldBy::Queue => remote_rules::unread(follow, told, error.code, about, &ours, at_ms),
                    ToldBy::Unknown => Vec::new(),
                }
            })
            .await;
        self.after_judging(judged).await;
    }

    /// Separate from GitHub reads so a stuck network call or a spent limit cannot postpone a deadline.
    #[expect(clippy::disallowed_methods, reason = "how often follows are looked at for any past its deadline")]
    pub(crate) async fn watch_follow_deadlines(self: Arc<Self>) {
        loop {
            let at_ms = self.now_ms();
            let expired = self.blocking(move |store| store.expire_remote_follows(at_ms)).await;
            if let Ok(judged) = expired
                && !judged.changed.is_empty()
            {
                self.wait_reads_settled().await;
                self.after_judging(judged).await;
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
