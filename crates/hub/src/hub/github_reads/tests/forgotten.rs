use std::sync::Arc;
use std::time::Duration;

use github::{PullRequestState, References};
use protocol::client::workspaces::WorkspacesClient;
use protocol::model::{GithubRepositoryName, IssueNumber, OwnPullRequestDetail, OwnPullRequestSaid, PrState};

use super::super::Forgotten;
use crate::hub::observations::{WorkspacePullRequest, WorkspacePullRequestDetail};
use crate::hub::tests::{archived, forget_github, forget_github_but_a_summary, hub_on_github_with};
use crate::hub::{Followed, Hub};

async fn archived_with_a_merged_pull_request(
    dir: &std::path::Path,
) -> (Arc<Hub>, github::PullRequests, github::StandIn) {
    let (hub, pull_requests, github) = hub_on_github_with(dir, &References::default()).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    archived(&hub);
    pull_requests.set(7, PullRequestState::Merged);
    tokio::spawn(hub.clone().observe_github());
    (hub, pull_requests, github)
}

fn stands(hub: &Hub) -> Option<PrState> {
    let said: OwnPullRequestSaid = hub.observation_value::<WorkspacePullRequest>(&"w".into())?;
    Some(said.pull_request?.pull_request.summary.state)
}

fn has_checks(hub: &Hub) -> bool {
    let detail: Option<OwnPullRequestDetail> = hub.observation_value::<WorkspacePullRequestDetail>(&"w".into());
    detail.and_then(|detail| detail.pull_request).is_some_and(|pull_request| pull_request.checks.is_some())
}

async fn linked_to(hub: &Hub) -> Option<u64> {
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    workspace.pull_request_linked().map(|link| link.number.get())
}

/// The record keeps its link too.
#[tokio::test]
async fn an_archived_workspaces_pull_request_the_cache_forgot_is_read_again_while_the_directory_is_watched() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _pull_requests, _github) = archived_with_a_merged_pull_request(dir.path()).await;
    forget_github(&hub);
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _index = hub.store.watch_index();
    let control = hub.follow([Followed::Hub]);
    api.list().snapshot().await.unwrap();
    assert!(hub.forgotten_followed().is_empty());
    drop(control);
    let _list = api.list().watch().await.unwrap();

    tokio::spawn(hub.clone().watch_followed_references());

    waiting::task::wait("the pull request, merged", || stands(&hub) == Some(PrState::Merged)).await;
    assert_eq!(linked_to(&hub).await, Some(7), "the record keeps its link");
}

#[tokio::test]
async fn an_archived_workspaces_pull_request_the_cache_has_only_the_summary_of_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _pull_requests, _github) = archived_with_a_merged_pull_request(dir.path()).await;
    forget_github_but_a_summary(&hub);
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _list = api.list().watch().await.unwrap();

    tokio::spawn(hub.clone().watch_followed_references());

    let whole = || stands(&hub) == Some(PrState::Merged) && has_checks(&hub);
    waiting::task::wait("the pull request, merged, with its checks", whole).await;
}

#[tokio::test]
async fn an_archived_workspace_recovers_its_whole_merged_stack_from_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pulls, github) = archived_with_a_merged_pull_request(dir.path()).await;
    pulls.set_from(3, PullRequestState::Merged, "lower");
    pulls.stack(&[3, 7]);
    forget_github(&hub);
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _list = api.list().watch().await.unwrap();
    tokio::spawn(hub.clone().watch_followed_references());

    let stack = || hub.observation_value::<WorkspacePullRequestDetail>(&"w".into())?.pull_request?.stack;
    waiting::task::wait("merged stack in workspace detail", || stack().is_some_and(|s| s.members.is_some())).await;

    let stack = stack().unwrap();
    assert!(stack.dependencies.is_empty());
    let members: Vec<_> = stack.members.unwrap().into_iter().map(|m| (m.number.get(), m.state)).collect();
    assert_eq!(members, [(3, Some(PrState::Merged)), (7, Some(PrState::Merged))]);
    assert!(github.asked().iter().all(|query| !query.contains("p3: pullRequest")));
}

#[tokio::test]
async fn an_archived_workspaces_pull_request_that_couldnt_be_read_again_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = archived_with_a_merged_pull_request(dir.path()).await;
    forget_github(&hub);
    pull_requests.fail(true);
    let asked = github.asked().len();
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _list = api.list().watch().await.unwrap();

    tokio::spawn(hub.clone().watch_followed_references());
    waiting::task::wait("a read that fails", || github.asked().len() > asked).await;
    pull_requests.fail(false);

    waiting::task::wait("the pull request, merged", || stands(&hub) == Some(PrState::Merged)).await;
    assert_eq!(linked_to(&hub).await, Some(7), "the record keeps its link");
}

#[test]
fn a_forgotten_pull_request_is_tried_again_only_once_its_due_and_less_often_each_time() {
    let link = |n: u64| protocol::model::PullRequestLink {
        review: None,
        repository: GithubRepositoryName::named("o/r"),
        number: IssueNumber::try_from(n).unwrap(),
        url: format!("https://github.com/o/r/pull/{n}"),
    };
    let forgotten = Forgotten::default();
    let (again, start) = (Duration::from_secs(60), std::time::Instant::now());
    let ada = crate::hub::pull_requests::ReadsAs("ada".into());
    let grace = crate::hub::pull_requests::ReadsAs("grace".into());
    let due = |after: u64, numbers: &[u64]| {
        let links = numbers.iter().map(|n| link(*n)).collect();
        let due = forgotten.due(&ada, links, again, start + Duration::from_secs(after));
        due.iter().map(|link| link.number.get()).collect::<Vec<_>>()
    };

    assert_eq!(due(0, &[7, 7]), [7], "once, however many ask");
    assert_eq!(forgotten.due(&grace, vec![link(7)], again, start), [link(7)]);
    assert_eq!(due(59, &[7, 8]), [8], "not 7 again yet");
    assert_eq!(due(60, &[7, 8]), [7], "7 is due, and 8 isn't yet");
    assert_eq!(due(60 + 119, &[7]), Vec::<u64>::new(), "twice as long after the second try");
    assert_eq!(due(60 + 120, &[7]), [7]);
    let mut at = 180;
    for wait in [240, 480, 960, 1800, 1800] {
        assert_eq!(due(at + wait - 1, &[7]), Vec::<u64>::new(), "not before {wait}s");
        assert_eq!(due(at + wait, &[7]), [7], "after {wait}s, half an hour at the longest");
        at += wait;
    }
}
