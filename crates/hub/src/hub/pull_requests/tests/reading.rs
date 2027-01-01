//! These tests run on the real clock, since a call to the stand-in for GitHub would race tokio's.

use github::PullRequestState;
use protocol::model::{
    Branches, CheckCounts, GitFile, GitStatus, Head, Local, OwnPullRequest, PrState, PullRequestFound,
    PullRequestLinked,
};

use super::super::*;
use crate::hub::stand_in_workers::{a_turn, hub_with_stand_in_workers_reading};
use crate::hub::tests::{hub_on_github, hub_on_github_timed, hub_without_account, pushed};
use crate::timers::Timers;

pub(super) fn queries(github: &github::StandIn) -> Vec<String> {
    github.asked().into_iter().filter(|asked| asked.starts_with("post /graphql ")).collect()
}

pub(super) const CLIENTS_TAKE_A_READ: Timers =
    Timers { fresh_for_clients: Timers::DEFAULT.fresh_for_clients, ..Timers::FOR_TESTS };

pub(super) fn known(hub: &Hub) -> Option<OwnPullRequest> {
    hub.known_of(&hub.store.get_workspace(&"w".into()).unwrap()).and_then(|found| found.pull_request)
}

pub(super) fn numbered(own: &OwnPullRequest) -> (u64, PrState) {
    (own.pull_request.number.get(), own.pull_request.said().state)
}

pub(super) fn counts(own: &OwnPullRequest) -> CheckCounts {
    own.pull_request.checks_said().expect("its checks were read").counts()
}

pub(in crate::hub) async fn project_reads_as_grace(hub: &Hub) -> protocol::model::GithubAccountId {
    let project = hub.store.get_project(&"r".into()).unwrap();
    let account = crate::hub::tests::connect_github(hub, 8, "grace", "g-token");
    hub.project_github_set(protocol::client::github_accounts::ProjectGithubSet {
        project: project.id,
        expected: project.rev,
        account: Some(account.clone()),
        apply_to: vec![],
    })
    .await
    .unwrap();
    account
}

#[tokio::test]
async fn an_agent_reads_as_the_project_even_when_the_hub_has_no_default() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let account = project_reads_as_grace(&hub).await;
    hub.github_logins.set_default(None, hub.now_ms()).unwrap();
    hub.pull_request_for_agent(&"w".into()).await.unwrap().unwrap();
    let reads = queries(&github);
    assert!(!reads.is_empty());
    assert!(reads.iter().all(|read| read.contains("bearer g-token")));
    hub.github_account_disconnect(account).await.unwrap();
    assert!(hub.pull_request_for_agent(&"w".into()).await.is_err());
    assert_eq!(queries(&github).len(), reads.len());
}

#[tokio::test]
async fn an_agent_hears_that_a_read_failed_where_a_client_is_shown_what_was_known() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    pull_requests.fail(true);

    let agent = hub.pull_request_for_agent(&"w".into()).await;
    let client = hub.workspace_pull_request("w".into()).await;

    assert!(agent.is_err(), "{agent:?}");
    assert_eq!(client.unwrap().map(|pr| numbered(&pr).0), Some(7));
}

#[tokio::test]
async fn an_agent_is_refused_the_part_of_githubs_limit_kept_for_everything_else() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    pull_requests.leave(10);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let asked = queries(&github).len();

    let agent = hub.pull_request_for_agent(&"w".into()).await;

    assert_eq!(agent.unwrap_err().code, ErrorCode::Unavailable, "not what the client's read found");
    assert_eq!(queries(&github).len(), asked, "GitHub wasn't asked");
}

#[tokio::test]
async fn a_switch_reads_only_while_what_is_known_is_another_branchs() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let id = WorkspaceId::from("w");
    hub.workspace_pull_request(id.clone()).await.unwrap();
    let a_read = queries(&github).len();
    let linked = hub.store.get_workspace(&id).unwrap().pull_request_link.unwrap();

    hub.read_pull_request(&id, Asked::Waiting, When::OnAnotherBranch).await.unwrap();
    let found_on_it = queries(&github).len() - a_read;
    hub.store.set_workspace_pull_request(&id, Some(&linked), Some(&BranchName::from("aspen"))).unwrap();
    hub.read_pull_request(&id, Asked::Waiting, When::OnAnotherBranch).await.unwrap();

    assert_eq!(found_on_it, 0, "what's known was found on the branch checked out");
    assert!(queries(&github).len() > a_read);
    assert_eq!(known(&hub).map(|pr| pr.pull_request.said().about.title.clone()), Some("Change 7".into()));
}

/// A pull request from another branch isn't the workspace's, so with none from its branch the app offers to make one.
#[tokio::test]
async fn a_workspace_has_the_pull_request_from_the_branch_its_branch_is_pushed_to() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set_from(8, PullRequestState::Open, "another");

    let none = hub.workspace_pull_request("w".into()).await.unwrap();
    pull_requests.set(7, PullRequestState::Merged);
    let merged = hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(none, None, "#8 is from another branch");
    let workspace = hub.store.get_workspace(&"w".into()).unwrap();
    assert_eq!(workspace.pull_request_linked().map(|link| link.number.get()), Some(7));
    assert_eq!(hub.known_of(&workspace), Some(PullRequestFound { pull_request: merged.clone() }));
    assert_eq!(merged.as_ref().map(numbered), Some((7, PrState::Merged)));
    let asked = queries(&github);
    assert!(asked[0].contains(r#"headRefName:\"branch\""#), "{asked:?}");
}

#[tokio::test]
async fn a_clone_of_a_forks_pull_request_is_read_where_it_merges_into() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    let fork = protocol::model::RepoUrl::try_from("https://github.com/ada/project".to_string()).unwrap();
    // Added again, as a checkout seen again is, so its address is read again.
    hub.store.add_project(&"r".into(), &"repo-r".into(), "repo", "/repo", 0).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&fork)).unwrap();
    crate::hub::linked_on_github(&hub, &fork);
    let mut branches = pushed("head-7", "head-7", (0, 0));
    branches.had[0].upstream.as_mut().unwrap().address = Some(fork);
    hub.branches_known(&"w".into(), branches).await;
    pull_requests.set(7, PullRequestState::Open);

    let found = hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(found.map(|pr| numbered(&pr).0), Some(7));
    let asked = queries(&github);
    assert!(asked[0].contains(r#"r0: repository(owner:\"ada\",name:\"project\")"#), "{asked:?}");
    assert!(asked[0].contains(r#"n0: repository(owner:\"ada\",name:\"project\")"#), "{asked:?}");
    assert!(
        asked[1..].iter().all(|query| query.contains(r#"repository(owner:\"example\",name:\"project\")"#)
            && !query.contains(r#"owner:\"ada\""#)),
        "{asked:?}"
    );
}

#[tokio::test]
async fn with_no_account_to_read_as_a_workspace_with_nothing_known_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let pull_requests = github::PullRequests::default();
    let script = github::Script { pull_requests: Some(pull_requests.clone()), ..github::Script::default() };
    let github = github::StandIn::with(script).await;
    let hub = hub_without_account(dir.path(), github.api(), &Timers::FOR_TESTS);
    hub.branches_known(&"w".into(), pushed("head-7", "head-7", (0, 0))).await;
    pull_requests.set(7, PullRequestState::Open);

    let found = hub.workspace_pull_request("w".into()).await;

    assert_eq!(found.unwrap(), None);
    let recorded = hub.store.get_workspace(&"w".into()).unwrap().pull_request_link;
    assert_eq!(recorded, Some(PullRequestLinked { link: None }));
    assert!(queries(&github).is_empty(), "nothing to ask GitHub as");
}

#[tokio::test]
async fn a_pull_request_read_says_how_the_worktree_stands_against_it() {
    let dir = tempfile::tempdir().unwrap();
    let pull_requests = github::PullRequests::default();
    pull_requests.set(7, PullRequestState::Open);
    let github =
        github::StandIn::with(github::Script { pull_requests: Some(pull_requests), ..Default::default() }).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &github.api(), false);
    let file = |path: &str| GitFile { path: path.into(), orig_path: None, status: ".M".into() };
    let status = GitStatus { files: vec![file("a"), file("b")], ..GitStatus::default() };
    asked.on::<protocol::worker::GitStatus>(move |_| Some(Ok(status.clone())));
    hub.ensure_worker(&"w".into()).await.unwrap();
    hub.branches_known(&"w".into(), pushed("local", "head-7", (2, 0))).await;

    let local = hub.workspace_pull_request("w".into()).await.unwrap().unwrap().local;

    assert_eq!(local, Local { uncommitted: 2, ahead: 2, behind: 0 });
    hub.stop().await;
}

#[tokio::test]
async fn a_turn_without_a_branch_update_refreshes_the_pull_request_with_no_pane_open() {
    let dir = tempfile::tempdir().unwrap();
    let pulls = github::PullRequests::default();
    pulls.set(7, PullRequestState::Open);
    let script = github::Script { pull_requests: Some(pulls.clone()), ..Default::default() };
    let github = github::StandIn::with(script).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &github.api(), false);
    hub.ensure_worker(&"w".into()).await.unwrap();
    hub.branches_known(&"w".into(), pushed("local", "head-7", (0, 0))).await;
    let before = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    assert_eq!(numbered(&before), (7, PrState::Open));

    pulls.set(7, PullRequestState::Merged);
    a_turn(&hub, &asked, &"s".into(), protocol::prompt::Prompt::new("go"), None).await;

    waiting::task::wait("the merge to reach the workspace", || {
        known(&hub).as_ref().map(numbered) == Some((7, PrState::Merged))
    })
    .await;
    hub.stop().await;
}

#[tokio::test]
async fn a_detached_head_has_no_pull_request_and_asks_github_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let detached = Branches { head: Head::Detached { commit: "head-7".into() }, had: Vec::new() };
    hub.branches_known(&"w".into(), detached).await;

    let read = hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(read, None);
    assert!(queries(&github).is_empty(), "{:?}", queries(&github));
}

/// Found by the branch's name, since GitHub deleted the branch as it merged.
#[tokio::test]
async fn a_pull_request_whose_branch_github_deleted_as_it_merged_is_still_the_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    pull_requests.set(7, PullRequestState::Merged);
    pull_requests.delete_branch("branch");

    let merged = hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(merged.as_ref().map(numbered), Some((7, PrState::Merged)));
}

async fn waiting_until_merged(hub: &std::sync::Arc<Hub>, numbers: &[u64]) -> protocol::model::FollowId {
    use protocol::worker::{PullRequestWaitUntil, StartFollow};
    let numbers: Vec<_> = numbers.iter().map(|n| protocol::model::PullRequestNumber::try_from(*n).unwrap()).collect();
    let asked = StartFollow {
        pull_requests: protocol::model::PullRequestSelection::try_from(numbers).unwrap(),
        until: PullRequestWaitUntil::Merged,
        timeout_seconds: None,
        call: Some("call".into()),
        key: "call".into(),
    };
    let started = hub.start_pull_request_follow(&"w".into(), "s".into(), asked).await.unwrap();
    assert_eq!(started.follow.ended, None);
    started.follow.id
}

fn ended(hub: &Hub, wait: &protocol::model::FollowId) -> Option<protocol::model::FollowEnd> {
    hub.store.follow(wait).unwrap().ended.map(|ended| ended.how)
}

#[tokio::test]
async fn a_workspace_gets_the_stack_without_asking_for_lower_checks_until_a_follow_needs_them() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pulls, github) = hub_on_github(dir.path()).await;
    pulls.set_from(2, PullRequestState::Closed, "dropped");
    pulls.set_from(3, PullRequestState::Merged, "merged");
    pulls.set_from(6, PullRequestState::Open, "lower");
    pulls.set(7, PullRequestState::Open);
    pulls.stack(&[2, 3, 6, 7]);

    let workspace = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    let stack = workspace.pull_request.stack_said().unwrap();
    assert_eq!(stack.members.as_ref().unwrap().len(), 4);
    assert_eq!(stack.dependencies.iter().map(|n| n.get()).collect::<Vec<_>>(), [6]);
    assert!(queries(&github).iter().all(|query| !query.contains("p6: pullRequest")));

    let wait = waiting_until_merged(&hub, &[7]).await;
    assert!(queries(&github).iter().any(|query| query.contains("p6: pullRequest")));
    pulls.set(6, PullRequestState::Merged);
    let after = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    let stack = after.pull_request.stack_said().unwrap();
    assert!(stack.dependencies.is_empty());
    assert_eq!(stack.members.as_ref().unwrap()[2].state, Some(PrState::Merged));
    assert_eq!(ended(&hub, &wait), None);

    pulls.set(7, PullRequestState::Merged);
    let merged = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    assert_eq!(merged.pull_request.stack_said().unwrap().members.as_ref().unwrap().len(), 4);
    assert_eq!(ended(&hub, &wait), Some(protocol::model::FollowEnd::Merged));
    for read in queries(&github) {
        assert!(!read.contains("p2: pullRequest") && !read.contains("p3: pullRequest"));
    }
}

#[tokio::test]
async fn a_follow_on_the_workspaces_own_pull_request_ends_as_its_read_finds_it_merged() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let wait = waiting_until_merged(&hub, &[7]).await;
    pull_requests.set(7, PullRequestState::Merged);
    let before = queries(&github).len();

    let merged = hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(merged.map(|pr| numbered(&pr).1), Some(PrState::Merged));
    assert_eq!(ended(&hub, &wait), Some(protocol::model::FollowEnd::Merged));
    assert_eq!(queries(&github).len() - before, 3, "which branches have which, then one read of #7 for both");
}

/// #6, below #7 and merged already, is read with #7, so the wait can tell that #6 merged rather than left the stack.
#[tokio::test]
async fn a_follow_on_a_stack_under_the_workspaces_pull_request_ends_with_its_read() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set_from(6, PullRequestState::Merged, "lower");
    pull_requests.set(7, PullRequestState::Open);
    let wait = waiting_until_merged(&hub, &[6, 7]).await;
    pull_requests.set(7, PullRequestState::Merged);

    hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(ended(&hub, &wait), Some(protocol::model::FollowEnd::Merged));
}

#[tokio::test]
async fn a_client_asking_just_after_a_read_is_answered_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github_timed(dir.path(), &CLIENTS_TAKE_A_READ).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let a_read = queries(&github).len();
    pull_requests.set(7, PullRequestState::Passed);

    let soon = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    hub.github_cache.age(CLIENTS_TAKE_A_READ.fresh_for_clients);
    let later = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();

    let soon_counts = counts(&soon);
    assert_eq!((numbered(&soon).0, soon_counts.pending, soon_counts.passed), (7, 1, 0), "what the read found");
    assert_eq!(counts(&later).passed, 1, "read again");
    assert_eq!(queries(&github).len(), 2 * a_read);
}

/// An agent may have opened one or pushed in its turn, and a client's read just before can't have seen it.
#[tokio::test]
async fn a_turn_ending_just_after_a_read_reads_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github_timed(dir.path(), &CLIENTS_TAKE_A_READ).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    pull_requests.set(7, PullRequestState::Passed);
    hub.read_pull_request_after_turn(&"w".into());

    let hub = &hub;
    waiting::task::wait_ok_async(|| async move {
        let passed = known(hub).map(|pr| counts(&pr).passed);
        if passed == Some(1) { Ok(()) } else { Err(format!("read again, but {passed:?} checks passed")) }
    })
    .await;
}

/// Each read is newer than the last, so what's compared is what GitHub said, not when.
#[tokio::test]
async fn a_pull_request_that_comes_back_the_same_waits_longer_each_time() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    // Merged, so it isn't moving on GitHub, which would keep it at the soonest.
    pull_requests.set(7, PullRequestState::Merged);
    let id = WorkspaceId::from("w");
    let mut every = Vec::new();
    for _ in 0..3 {
        hub.read_pull_request(&id, Asked::InTurn, When::Always).await.unwrap();
        every.push(hub.pull_requests.schedules.lock().get(&id).unwrap().every);
    }

    assert_eq!(every, [Duration::from_mins(2), Duration::from_mins(4), Duration::from_mins(8)]);
}
