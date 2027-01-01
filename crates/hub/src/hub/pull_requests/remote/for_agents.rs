//! Read by the hub itself, so a read needs no worker, and each agent reads as its project.

use github::PullRequestsAsk;

use super::{
    ApiError, Arc, Asked, ErrorCode, Hub, Instant, PullRequestSelection, PullRequestsSnapshot, ReadsHeld, WorkspaceId,
};
use crate::jobs;

impl Hub {
    /// No sooner than [`crate::Timers::agent_spacing`] after the last. Returns its agents' reads held back, so a wait
    /// is recorded before another of them can judge it.
    pub(in crate::hub) async fn read_remote_for_agent(
        self: &Arc<Self>,
        id: &WorkspaceId,
        selection: PullRequestSelection,
    ) -> Result<(PullRequestsSnapshot, ReadsHeld), ApiError> {
        jobs::step("waiting for the workspace's turn to read its pull requests");
        let gate = self.pull_requests.agent_gates.lock().entry(id.clone()).or_default().clone();
        let held = gate.lock_owned().await;
        self.pull_requests.space_out(id, self.timers.agent_spacing).await;
        self.pull_requests.remote_read_at.lock().insert(id.clone(), Instant::now());
        let workspace = self.workspace(id).await?;
        let repository = self.on_github(&workspace).await?;
        let (reads_as, token) = self.reading_as(Some(&workspace.project_id))?;
        self.pull_requests.limits.allows(&reads_as, Asked::Agent, self.now_ms()).map_err(|_| {
            ApiError::new(
                ErrorCode::Worker,
                "GitHub's limit for reading pull requests is nearly used up until it resets",
            )
        })?;
        jobs::step("waiting for GitHub to answer for the pull requests");
        let ask = PullRequestsAsk::selected(repository, selection).with_open_dependencies();
        let read = self.read_pull_requests(&reads_as, &token, vec![ask], Asked::Agent.leaving()).await;
        self.github_said(&reads_as, read.rate_limit);
        let answer = read.answers.into_iter().next().ok_or_else(|| ApiError::new(ErrorCode::Worker, "no answer"))?;
        let snapshot = answer.map_err(|unread| unread.error)?.snapshot;
        Ok((snapshot, held))
    }
}
