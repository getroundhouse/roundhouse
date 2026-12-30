use github::PullRequestState;
use protocol::client::ErrorCode;
use protocol::client::workspaces::WorkspacesClient;
use protocol::model::{GithubLoginKind, PrState, PullRequestLinked};

use super::super::reading::{Asked, When};
use super::reading::{CLIENTS_TAKE_A_READ, known, numbered, queries};
use crate::github_logins::DefaultCredential;
use crate::hub::Hub;
use crate::hub::tests::{archived, forget_github, hub_on_github, hub_on_github_timed, pushed};
use crate::timers::Timers;

/// The second ask still reads, since the first read began before it, but a third, asked while the second waits,
/// shares its answer.
#[tokio::test]
async fn a_read_asked_for_while_another_waits_shares_its_answer() {
    assert_eq!(
        reads_of_three_asks_while_one_is_held(&Timers::FOR_TESTS).await,
        2,
        "the third shared the second's read"
    );
}

#[tokio::test]
async fn asks_made_while_a_read_is_on_its_way_take_what_it_finds() {
    assert_eq!(reads_of_three_asks_while_one_is_held(&CLIENTS_TAKE_A_READ).await, 1, "the others shared the first's");
}

#[tokio::test]
async fn an_ask_after_a_push_reads_again_rather_than_take_a_read_from_before() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github_timed(dir.path(), &CLIENTS_TAKE_A_READ).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let a_read = queries(&github).len();
    hub.workspace_pull_request("w".into()).await.unwrap();
    assert_eq!(queries(&github).len(), a_read, "an ask just after a read takes what it found");

    hub.branches_known(&"w".into(), pushed("pushed", "pushed", (0, 0))).await;
    hub.workspace_pull_request("w".into()).await.unwrap();

    assert!(queries(&github).len() > a_read, "read again after the push");
}

async fn reads_of_three_asks_while_one_is_held(timers: &Timers) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github_timed(dir.path(), timers).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let a_read = queries(&github).len();
    hub.github_cache.age(timers.fresh_for_clients);
    pull_requests.hold();
    let ask = || {
        let hub = hub.clone();
        tokio::spawn(async move { hub.workspace_pull_request("w".into()).await.unwrap() })
    };

    let first = ask();
    waiting::task::wait("the first to reach GitHub", || queries(&github).len() > a_read).await;
    let (second, third) = (ask(), ask());
    // Each asks before this test goes on, on a runtime of one thread, and waits for the first.
    tokio::task::yield_now().await;
    pull_requests.release();
    let answers = [first.await.unwrap(), second.await.unwrap(), third.await.unwrap()];

    assert!(answers.iter().all(|pr| pr.as_ref().map(|pr| numbered(pr).0) == Some(7)), "{answers:?}");
    assert_eq!(queries(&github).len() % a_read, 0, "whole reads");
    queries(&github).len() / a_read - 1
}

/// The pull request is read again in turn, which it wasn't while known to be merged.
#[tokio::test]
async fn a_pull_request_the_cache_forgot_is_not_known_until_its_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Merged);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _list = api.list().watch().await.unwrap();
    let due = |hub: &std::sync::Arc<Hub>| {
        let hub = hub.clone();
        hub.pull_requests.schedules.lock().clear();
        async move { hub.to_read_in_turn().await.into_iter().map(|w| w.id.to_string()).collect::<Vec<_>>() }
    };
    assert_eq!(known(&hub).map(|pr| numbered(&pr).1), Some(PrState::Merged));
    assert_eq!(due(&hub).await, Vec::<String>::new(), "merged, so done");

    forget_github(&hub);

    let workspace = hub.store.get_workspace(&"w".into()).unwrap();
    assert_eq!(workspace.pull_request_linked().map(|link| link.number.get()), Some(7), "the link stays");
    assert_eq!(hub.known_of(&workspace), None, "not known");
    assert_eq!(due(&hub).await, ["w"], "so it's read again");
}

/// The hub keeps that GitHub showed none, as whom and how its login is held.
#[tokio::test]
async fn a_repository_github_doesnt_show_leaves_the_pull_request_unknown_until_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    pull_requests.hide(true);
    hub.store.set_workspace_pull_request(&"w".into(), Some(&PullRequestLinked { link: None }), None).unwrap();

    let unread = hub.workspace_pull_request("w".into()).await;
    hub.observe_reads_ended().await;

    assert_eq!(unread.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "none is no longer known");
    let unseen = hub.unseen_of(&"w".into()).unwrap();
    let who = (unseen.repository.as_str(), unseen.username.as_str(), unseen.login);
    assert_eq!(who, ("example/project", "ada", GithubLoginKind::Token));
    assert_eq!(unseen.approve_at, None, "a token's account has no app to approve");

    pull_requests.hide(false);
    let found = hub.workspace_pull_request("w".into()).await.unwrap();
    hub.observe_reads_ended().await;

    assert_eq!(found.map(|pr| numbered(&pr).0), Some(7));
    assert_eq!(hub.unseen_of(&"w".into()), None);
}

#[tokio::test]
async fn a_denial_that_arrives_after_switching_accounts_doesnt_name_the_new_account() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.hide(true);
    pull_requests.hold();
    let reading = tokio::spawn({
        let hub = hub.clone();
        async move { hub.workspace_pull_request("w".into()).await }
    });
    waiting::task::wait("the first account to ask GitHub", || !queries(&github).is_empty()).await;
    super::project_reads_as_grace(&hub).await;
    pull_requests.release();
    assert_eq!(reading.await.unwrap().unwrap_err().code, ErrorCode::Unavailable);
    hub.observe_reads_ended().await;
    assert_eq!(hub.unseen_of(&"w".into()), None);

    hub.workspace_pull_request("w".into()).await.unwrap_err();
    hub.observe_reads_ended().await;
    assert_eq!(hub.unseen_of(&"w".into()).unwrap().username.as_str(), "grace");
}

/// Recording none would have an app offer to create one there.
#[tokio::test]
async fn a_read_that_fails_after_github_showed_no_repository_records_no_none() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.hide(true);
    hub.workspace_pull_request("w".into()).await.unwrap_err();
    hub.observe_reads_ended().await;
    let DefaultCredential::Account { account, .. } = hub.git_credential().borrow().clone() else { panic!() };
    hub.github_account_disconnect(account).await.unwrap();

    let failed = hub.workspace_pull_request("w".into()).await;
    hub.observe_reads_ended().await;

    assert_eq!(failed.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "not recorded as none");
    assert!(hub.unseen_of(&"w".into()).is_some(), "still unseen, as last heard");
}

#[tokio::test]
async fn an_archived_workspace_s_read_after_its_branches_moved_asks_and_records_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.branches_known(&"w".into(), pushed("local", "head-7", (2, 0))).await;
    hub.workspace_pull_request("w".into()).await.unwrap();
    let (asked, linked) = (queries(&github).len(), hub.store.get_workspace(&"w".into()).unwrap().pull_request_link);
    archived(&hub);
    hub.worktree_observations_gone(&"w".into()).await;

    // As the worker's word of its branches does once it's refused, where nothing was known before.
    hub.read_pull_request(&"w".into(), Asked::Agent, When::Always).await.unwrap();

    assert_eq!(queries(&github).len(), asked, "nothing asked of GitHub");
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, linked, "nothing recorded");
}

/// A workspace's branches aren't known on the first start after they left the database with no worker running. One
/// found before stays known, and none is recorded for one not looked for yet.
#[tokio::test]
async fn with_its_branches_not_known_a_read_asks_and_records_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.branches_known(&"w".into(), pushed("local", "head-7", (2, 0))).await;
    hub.workspace_pull_request("w".into()).await.unwrap();
    hub.observe_github_once().await;
    let asked = queries(&github).len();
    hub.worktree_observations_gone(&"w".into()).await;

    let found_before = hub.workspace_pull_request("w".into()).await.unwrap();
    let linked_before = hub.store.get_workspace(&"w".into()).unwrap().pull_request_link;
    hub.store.set_workspace_pull_request(&"w".into(), None, None).unwrap();
    let not_looked_for = hub.workspace_pull_request("w".into()).await;

    assert_eq!(found_before.as_ref().map(numbered), Some((7, PrState::Open)), "as last read");
    assert_eq!(found_before.map(|own| own.local.ahead), Some(2), "as it stood then, not as nothing to push");
    assert_eq!(linked_before.and_then(|linked| linked.link).map(|link| link.number.get()), Some(7));
    assert_eq!(not_looked_for.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "no none recorded");
    assert_eq!(queries(&github).len(), asked, "nothing asked of GitHub");
}

/// Out of reach, GitHub may well have one, so the read fails rather than say there's none, and nothing is recorded.
#[tokio::test]
async fn with_nothing_known_a_read_github_cant_answer_fails() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    pull_requests.fail(true);

    let failed = hub.workspace_pull_request("w".into()).await;

    assert_eq!(failed.map_err(|e| e.code), Err(ErrorCode::Worker), "GitHub's failure, not none");
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "still not looked at");
}

/// GitHub would refuse it anyway, and each refused call is one more against the agents sharing the limit. With
/// nothing known, the read fails, rather than saying there's none, which would offer to create one that may be there.
#[tokio::test]
async fn with_githubs_limit_spent_and_nothing_known_a_read_fails_without_asking_github() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    pull_requests.leave(0);
    // Which GitHub's answer says leaves nothing.
    let _ = hub.workspace_pull_request("w".into()).await;
    let asked = queries(&github).len();

    let refused = hub.workspace_pull_request("w".into()).await;

    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Unavailable), "refused by the hub, not by GitHub");
    assert_eq!(queries(&github).len(), asked, "nothing asked of GitHub");
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "still not looked at");
}
