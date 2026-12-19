//! A stand-in for GitHub in the test's own process, so it lasts across the hub starting again.

use client_core::Connection;
use hub::{GithubAnswer, GithubPullRequestState, GithubPullRequests, GithubScript, GithubStandIn, Watchers};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::model::{GithubToken, Observation, OwnSummary, Session, Workspace, WorkspaceId};
use protocol::testing::ENV_TEST_GITHUB_API;

use super::gh::{LOGGED_IN_AS, LOGGED_IN_WITH, StandInGh};
use super::{TestDaemon, git, wait_for_pull_request_looked_for, wait_until};

pub(crate) struct StandInGithub {
    stand_in: GithubStandIn,
    pull_requests: GithubPullRequests,
    _runtime: tokio::runtime::Runtime,
}

impl StandInGithub {
    pub(crate) fn start() -> Self {
        Self::with_repositories(None)
    }

    pub(crate) fn with_repositories(repositories: Option<hub::GithubRepositories>) -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let pull_requests = GithubPullRequests::default();
        // As GitHub knows the token a test daemon's hub is given as its default account's.
        let users = vec![(LOGGED_IN_WITH, GithubAnswer::user(1, LOGGED_IN_AS, None))];
        let script =
            GithubScript { repositories, users, pull_requests: Some(pull_requests.clone()), ..GithubScript::default() };
        let stand_in = runtime.block_on(GithubStandIn::with(script));
        Self { stand_in, pull_requests, _runtime: runtime }
    }

    /// Only answer queries for this repository, so asking the wrong one for a branch finds nothing.
    pub(crate) fn answer_for(&self, name: &str) {
        self.pull_requests.rename(name);
    }

    pub(crate) fn say(&self, number: u64, state: GithubPullRequestState) {
        self.pull_requests.set(number, state);
    }

    /// Returns once the read of its pull request that the push brings is recorded, so it can't land after a read the
    /// test makes.
    pub(crate) fn pushed_workspace(&self, daemon: &TestDaemon, client: &Connection) -> (Workspace, Session) {
        let (workspace, session) = workspace_on_github(daemon, client);
        self.push(&workspace);
        wait_for_pull_request_looked_for(client, &workspace.id);
        (workspace, session)
    }

    /// Leaves the workspace's branch as a push would, as far as the worktree knows. Returns once the hub has asked
    /// GitHub for the branch's pull request, since a read made before then can find none.
    pub(crate) fn push(&self, workspace: &Workspace) {
        let asked = self.queries();
        let path = std::path::PathBuf::from(workspace.path.as_ref().unwrap());
        let branch = workspace.branch.as_str();
        git(&path, &["update-ref", &format!("refs/remotes/origin/{branch}"), "HEAD"]);
        git(&path, &["branch", "-q", "--set-upstream-to", &format!("origin/{branch}")]);
        wait_until("the read the push brings to ask GitHub", || self.queries() > asked);
    }

    pub(crate) fn say_from(&self, number: u64, state: GithubPullRequestState, branch: &str) {
        self.pull_requests.set_from(number, state, branch);
    }

    pub(crate) fn fail(&self, failing: bool) {
        self.pull_requests.fail(failing);
    }

    pub(crate) fn leave(&self, remaining: u32) {
        self.pull_requests.leave(remaining);
    }

    /// Leaving out the hub's reads of what a repository is, which link its project.
    pub(crate) fn queries(&self) -> usize {
        let of_pull_requests = |asked: &&String| asked.starts_with("post /graphql ") && !asked.contains(" sshUrl ");
        self.stand_in.asked().iter().filter(of_pull_requests).count()
    }

    pub(crate) fn hold(&self) {
        self.pull_requests.hold();
    }

    pub(crate) fn release(&self) {
        self.pull_requests.release();
    }

    pub(crate) fn daemon(&self) -> (TestDaemon, StandInGh) {
        self.daemon_watching(Watchers::NONE)
    }

    pub(crate) fn daemon_watching(&self, watchers: Watchers) -> (TestDaemon, StandInGh) {
        let mut daemon = TestDaemon::start_with(vec![(ENV_TEST_GITHUB_API, self.stand_in.api()), watchers.env()]);
        git(&daemon.repo(), &["remote", "add", "origin", "https://github.com/example/project.git"]);
        let gh = StandInGh::start(&mut daemon);
        let connect = GithubAccountConnect { token: GithubToken::new(LOGGED_IN_WITH), id: None };
        daemon.client().call(connect).unwrap();
        (daemon, gh)
    }
}

pub(crate) fn workspace_on_github(daemon: &TestDaemon, client: &Connection) -> (Workspace, Session) {
    let made = daemon.workspace(client);
    wait_for_link(client);
    made
}

pub(crate) fn wait_for_link(client: &Connection) {
    wait_until("the repository's link", || {
        client.records().unwrap().projects.iter().any(|repo| repo.link.link().is_some())
    });
}

/// Reads the summary apps receive while interested in the workspace and its pull request.
pub(crate) fn pull_request_on(
    client: &Connection,
    id: &WorkspaceId,
    holds: impl Fn(&OwnSummary) -> bool,
) -> OwnSummary {
    use protocol::client::subscriptions::Subject;

    let _watching = client.follow(Subject::Workspace { id: id.clone() }).unwrap();
    super::observed::Observing::at(client, Subject::Hub)
        .until(
            "the workspace's pull request",
            |observation| match observation {
                Observation::WorkspacePullRequest { workspace_id, pull_request, .. } if workspace_id == id => {
                    super::observed::known(pull_request)?.pull_request.clone()
                }
                _ => None,
            },
            |summary| summary.is_some_and(&holds),
        )
        .unwrap()
}
