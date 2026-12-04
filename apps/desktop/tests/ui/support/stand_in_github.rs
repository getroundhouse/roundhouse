//! The stand-in answers as a test's script says, as the hub's own tests do in
//! `apps/daemon/tests/e2e/github_accounts.rs`.

#![cfg(test)]

use hub::{GithubAnswer, GithubPullRequests, GithubRepositories, GithubScript, GithubStandIn, Watchers};
use protocol::model::{GithubToken, Workspace, WorkspaceId};

use super::hub_ahead::HubAhead;
use super::stand_in_gh::StandInGh;
use super::{Stack, Ui, git, hub_environment};

/// The token of the stand-in's default account, `ada`, which `gh` there uses too.
const TOKEN: &str = "gho_made_up_for_ada";

/// The hub is stopped first, as the fields are dropped in order, so it never calls a stand-in that has gone.
pub(crate) struct StandInGithub {
    _hub: HubAhead,
    github: GithubStandIn,
    _serving: tokio::runtime::Runtime,
}

impl Stack {
    pub(crate) fn start_hub_with_stand_in_github(&self, script: GithubScript) -> StandInGithub {
        self.start_hub_with_stand_in_github_watching(script, Watchers::NONE)
    }

    pub(crate) fn start_hub_with_stand_in_github_watching(
        &self,
        script: GithubScript,
        watchers: Watchers,
    ) -> StandInGithub {
        let serving = tokio::runtime::Runtime::new().unwrap();
        let github = serving.block_on(GithubStandIn::with(script));
        let (watchers, enabled) = watchers.env();
        let mut environment = hub_environment();
        environment.set(protocol::testing::ENV_TEST_GITHUB_API, github.api()).set(watchers, enabled);
        let hub = self.start_hub_ahead(&environment);
        StandInGithub { _hub: hub, github, _serving: serving }
    }
}

/// The machine's own `gh` is a stand-in too, logged in as `ada`, so nothing an agent asks `gh` reaches GitHub. The hub
/// goes first, as with [`StandInGithub`].
pub(crate) struct ReadingStandInGithub {
    _gh: StandInGh,
    pub(crate) pull_requests: GithubPullRequests,
    _github: GithubStandIn,
    _serving: tokio::runtime::Runtime,
}

impl StandInGithub {
    /// How many requests came whose line starts with `line`, lowercased, such as `get /app/installations`.
    pub(crate) fn asked(&self, line: &str) -> usize {
        self.github.asked().iter().filter(|asked| asked.starts_with(line)).count()
    }
}

impl Stack {
    /// The repository's `origin` is on github.com as example/project, so the hub knows which repository its pull
    /// requests are of.
    pub(crate) fn start_hub_reading_stand_in_github(&self) -> ReadingStandInGithub {
        git(&self.repo(), &["remote", "add", "origin", "https://github.com/example/project.git"]);
        let serving = tokio::runtime::Runtime::new().unwrap();
        let pull_requests = GithubPullRequests::default();
        let users = vec![(TOKEN, GithubAnswer::user(1, "ada", None))];
        let script = GithubScript { users, pull_requests: Some(pull_requests.clone()), ..GithubScript::default() };
        let github = serving.block_on(GithubStandIn::with(script));
        // As `gh` 2.103 prints it, with only what's read of it.
        let logged_in = r#"[ "$1 $2" = 'auth status' ] && exec echo '{"hosts":{"github.com":[{"state":"success","active":true,"login":"ada"}]}}'
[ "$1 $2" = 'auth token' ] && exec echo 'gho_made_up_for_ada'"#;
        let mut environment = hub_environment();
        environment.set(protocol::testing::ENV_TEST_GITHUB_API, github.api());
        let gh = self.start_hub_with_gh(&mut environment, logged_in);
        self.client().github_account_connect(GithubToken::new(TOKEN), None).unwrap();
        ReadingStandInGithub { _gh: gh, pull_requests, _github: github, _serving: serving }
    }
}

/// The hub goes first, as with [`StandInGithub`].
pub(crate) struct ListingStandInGithub {
    _hub: HubAhead,
    pub(crate) repositories: GithubRepositories,
    _github: GithubStandIn,
    _serving: tokio::runtime::Runtime,
}

impl Stack {
    /// The stand-in shows `ada` no repository until a test sets them.
    pub(crate) fn start_hub_listing_stand_in_github(&self) -> ListingStandInGithub {
        let serving = tokio::runtime::Runtime::new().unwrap();
        let repositories = GithubRepositories::default();
        let users = vec![(TOKEN, GithubAnswer::user(1, "ada", None))];
        let script = GithubScript { users, repositories: Some(repositories.clone()), ..GithubScript::default() };
        let github = serving.block_on(GithubStandIn::with(script));
        let mut environment = hub_environment();
        environment.set(protocol::testing::ENV_TEST_GITHUB_API, github.api());
        let hub = self.start_hub_ahead(&environment);
        self.client().github_account_connect(GithubToken::new(TOKEN), None).unwrap();
        ListingStandInGithub { _hub: hub, repositories, _github: github, _serving: serving }
    }
}

impl Ui<'_> {
    /// Pushes the workspace's branch, and waits until the read of its pull request the push brings has found it, so
    /// that read can't land after a test's read. Returns the branch, and the commit it's at.
    pub(crate) fn push(&mut self, id: &WorkspaceId) -> (String, String) {
        let (path, branch) = pushed(self, id);
        // Its branches are its own level's, which nothing here follows.
        self.wait("the push to be read", |ui| record(ui, id).pull_request_link.is_some());
        let head = git(&path, &["rev-parse", "HEAD"]).trim().to_string();
        (branch, head)
    }
}

fn record(ui: &Ui<'_>, id: &WorkspaceId) -> Workspace {
    ui.view().records().workspaces().iter().find(|w| &w.id == id).cloned().unwrap()
}

/// Returns its worktree and its branch.
fn pushed(ui: &Ui<'_>, id: &WorkspaceId) -> (std::path::PathBuf, String) {
    let workspace = record(ui, id);
    let (path, branch) = (std::path::PathBuf::from(workspace.path.unwrap()), workspace.branch.to_string());
    git(&path, &["update-ref", &format!("refs/remotes/origin/{branch}"), "HEAD"]);
    git(&path, &["branch", "-q", "--set-upstream-to", &format!("origin/{branch}")]);
    (path, branch)
}
