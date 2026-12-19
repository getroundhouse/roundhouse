use std::path::Path;
use std::sync::Arc;

use github::{Github, GithubConfig, PullRequests, References, Script, StandIn};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::model::{Apart, Branch, BranchName, Branches, CommitId, Head, RemoteName, RepoUrl, Upstream};

use super::super::Hub;
use super::fixtures::{described, hub_timed};
use crate::github_logins::Connect;
use crate::timers::Timers;

/// Its repository `r` is example/project on github.com, and its default GitHub account is `ada`, whose token is
/// `a-token`. It runs with a test's timers, since a test that calls a stand-in can't pause tokio's clock.
pub(crate) fn hub_reading_github(dir: &Path, api: String) -> Arc<Hub> {
    hub_reading_github_timed(dir, api, &Timers::FOR_TESTS)
}

pub(crate) fn hub_reading_github_timed(dir: &Path, api: String, timers: &Timers) -> Arc<Hub> {
    let hub = hub_without_account(dir, api, timers);
    reading_as_ada(&hub);
    hub
}

pub(crate) fn hub_without_account(dir: &Path, api: String, timers: &Timers) -> Arc<Hub> {
    let hub = hub_timed(dir, vec![described()], Github::new(GithubConfig::at(api)), timers);
    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let address = RepoUrl::try_from("https://github.com/example/project".to_string()).unwrap();
    crate::hub::read_and_linked(&hub, &address);
    hub
}

/// Connects ada's account as connecting it would, without asking GitHub whose it is.
pub(crate) fn reading_as_ada(hub: &Hub) {
    connect_github(hub, 7, "ada", "a-token");
}

pub(crate) fn connect_github(hub: &Hub, id: u64, name: &str, token: &str) -> protocol::model::GithubAccountId {
    let asked = GithubAccountConnect { token: protocol::model::GithubToken::new(token), id: None };
    let connect = Connect::new(asked, crate::store::now_ms()).unwrap();
    let user = protocol::model::GithubUser { id: protocol::model::GithubUserId::new(id), name: name.into() };
    let owner = github::TokenOwner { user, profile: github::GithubProfile::default(), ends_at_ms: None };
    hub.github_logins.connected(&connect, &owner).unwrap().account.id
}

/// A stand-in for GitHub answering from the pull requests a test sets, and a hub reading it as [`hub_reading_github`]
/// makes one, with `w` on `branch` at `head-7`, pushed to origin's `branch` at the same commit, as the stand-in's
/// pull requests are from, and #7 is at.
pub(crate) async fn hub_on_github(dir: &Path) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_timed(dir, &Timers::FOR_TESTS).await
}

pub(crate) async fn hub_on_github_timed(dir: &Path, timers: &Timers) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_answering(dir, timers, None).await
}

pub(crate) async fn hub_on_github_with(dir: &Path, references: &References) -> (Arc<Hub>, PullRequests, StandIn) {
    hub_on_github_answering(dir, &Timers::FOR_TESTS, Some(references.clone())).await
}

async fn hub_on_github_answering(
    dir: &Path,
    timers: &Timers,
    references: Option<References>,
) -> (Arc<Hub>, PullRequests, StandIn) {
    let pull_requests = PullRequests::default();
    let github =
        StandIn::with(Script { pull_requests: Some(pull_requests.clone()), references, ..Script::default() }).await;
    let hub = hub_reading_github_timed(dir, github.api(), timers);
    hub.branches_known(&"w".into(), pushed("head-7", "head-7", (0, 0))).await;
    (hub, pull_requests, github)
}

/// `branch` checked out at `tip`, pushed to origin's `branch`, at `pushed`, `apart` from it as (ahead, behind), on
/// github.com.
pub(crate) fn pushed(tip: &str, pushed: &str, apart: (u32, u32)) -> Branches {
    let name = BranchName::from("branch");
    let upstream = Upstream {
        remote: RemoteName::from("origin"),
        name: name.clone(),
        tip: Some(CommitId::from(pushed)),
        address: Some(RepoUrl::try_from("https://github.com/example/project.git".to_string()).unwrap()),
        apart: Some(Apart { ahead: apart.0, behind: apart.1 }),
    };
    let branch = Branch { name: name.clone(), tip: CommitId::from(tip), upstream: Some(upstream) };
    Branches { head: Head::Branch { name }, had: vec![branch] }
}

pub(crate) fn forget_github(hub: &Hub) {
    hub.github_cache.age(std::time::Duration::from_hours(24 * 8));
    hub.github_cache.keep(Vec::new(), crate::store::now_ms());
}

pub(crate) fn forget_github_but_a_summary(hub: &Hub) {
    let workspace = hub.store.get_workspace(&"w".into()).unwrap();
    let own = hub.known_of(&workspace).and_then(|found| found.pull_request).expect("w's pull request, read");
    forget_github(hub);
    let summary = protocol::model::PullRequest { history: None, stack: None, checks: None, ..own.pull_request };
    let number = protocol::model::IssueNumber::try_from(summary.number.get()).unwrap();
    let item = crate::github_cache::Item::new(&summary.repository, number);
    let kept = protocol::model::Reference::PullRequest(summary);
    hub.github_cache.keep(vec![(item, Ok(Some(kept)))], crate::store::now_ms());
}

pub(crate) fn github_kept(hub: &Hub, ask: &protocol::model::ReferenceAsk, reference: protocol::model::Reference) {
    let item = crate::github_cache::Item::new(&ask.repository, ask.number);
    hub.github_cache.keep(vec![(item, Ok(Some(reference)))], crate::store::now_ms());
}
