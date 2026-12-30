//! GitHub's stand-in is called on the real clock, since a call to it would race tokio's. A worker's stand-in runs on
//! tokio's, which moves on by itself while every task waits.

use std::sync::Arc;
use std::time::Duration;

use github::{Answer, PullRequestState, PullRequests, Script, StandIn};
use protocol::client::ObservationNotice;
use protocol::client::workspaces::WorkspacesClient;
use protocol::fixtures::{pull_request_wait, pull_requests_of, workspace};
use protocol::model::{Follow, FollowEnd, FollowId, Observation, Observed, OwnPullRequestSaid, ToldBy, WorkspaceId};

use crate::hub::tests::{hub_on_github, hub_reading_github, pushed};
use crate::hub::{Followed, Hub};
use crate::store::tests::new_chat;

async fn soon(what: &str, done: impl Fn() -> bool) {
    waiting::task::wait(format!("{what} never happened"), done).await;
}

fn follow(id: &str) -> Follow {
    Follow { told_by: ToldBy::Prompt, ..pull_request_wait(id) }
}

fn v() -> WorkspaceId {
    WorkspaceId::from("v")
}

fn waiting_in_w(dir: &std::path::Path, api: String) -> (Arc<Hub>, FollowId) {
    let hub = hub_reading_github(dir, api);
    hub.store
        .insert_workspace(&workspace("v"), &crate::store::WorkspacePlacement::local_checkout("/repo"), None)
        .unwrap();
    hub.store.workspace_ready(&v(), "/v", &"birch".into(), "main").unwrap();
    let wait = hub.store.start_follow(&follow("a")).unwrap().id;
    (hub, wait)
}

fn waiting_in_v_too(hub: &Hub) -> FollowId {
    waiting_by(hub, v(), "t")
}

fn waiting_by(hub: &Hub, workspace: WorkspaceId, chat: &str) -> FollowId {
    hub.store.create_chat(&new_chat(chat, workspace.as_str()), crate::store::Creation::Seed).unwrap().unwrap();
    let wait = Follow { workspace_id: workspace, chat_id: chat.into(), ..follow(chat) };
    hub.store.start_follow(&wait).unwrap().id
}

fn read_error(hub: &Hub, wait: &FollowId) -> Option<String> {
    pull_requests_of(&hub.as_read(hub.store.follow(wait).unwrap())).watch.clone().unwrap().read_error
}

fn ended(hub: &Hub, wait: &FollowId) -> Option<FollowEnd> {
    hub.store.follow(wait).unwrap().ended.map(|ended| ended.how)
}

#[tokio::test]
async fn a_detail_watch_refreshes_only_its_workspace_without_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    crate::store::tests::another_workspace(hub.store(), "v");
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let id = WorkspaceId::from("w");

    let _detail = api.detail(id.clone()).watch().await.unwrap();
    soon("the initial read", || hub.pull_requests.schedules.lock().contains_key(&id)).await;
    assert!(hub.to_read_in_turn().await.is_empty());
    hub.pull_requests.schedules.lock().remove(&id);
    let due = hub.to_read_in_turn().await;

    assert_eq!(due.into_iter().map(|w| w.id).collect::<Vec<_>>(), [id]);
}

/// `w` and `v` are on the same branch, which nothing stops.
#[tokio::test]
async fn workspaces_due_as_one_token_are_read_together_without_a_worker() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    crate::hub::pull_requests::tests::project_reads_as_grace(&hub).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.store
        .insert_workspace(&workspace("v"), &crate::store::WorkspacePlacement::local_checkout("/repo"), None)
        .unwrap();
    hub.store.workspace_ready(&v(), "/v", &"birch".into(), "main").unwrap();
    hub.branches_known(&v(), pushed("head-7", "head-7", (0, 0))).await;
    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let _list = api.list().watch().await.unwrap();
    let number =
        |id: &WorkspaceId| hub.store.get_workspace(id).unwrap().pull_request_linked().map(|link| link.number.get());

    let watching = tokio::spawn(hub.clone().watch_pull_requests());
    soon("both being read", || number(&"w".into()).is_some() && number(&v()).is_some()).await;
    watching.abort();

    assert_eq!((number(&"w".into()), number(&v())), (Some(7), Some(7)));
    let queries: Vec<_> = github.asked().into_iter().filter(|asked| asked.starts_with("post /graphql ")).collect();
    assert!(queries[0].contains("r0: repository(") && queries[0].contains("r1: repository("), "{queries:?}");
    assert_eq!(queries.len(), 3, "which branches have which, then the pull request's two rounds: {queries:?}");
    assert!(queries.iter().all(|query| query.contains("authorization: bearer g-token")));
    assert!(hub.running_workers().is_empty(), "no worker was started to read them");
}

#[tokio::test]
async fn follows_due_as_one_token_are_read_together_and_end_as_the_read_finds() {
    let dir = tempfile::tempdir().unwrap();
    let github =
        StandIn::with(Script { graphql: Answer::pull_requests_read(&[(7, true), (7, true)]), ..Script::default() })
            .await;
    let (hub, wait) = waiting_in_w(dir.path(), github.api());
    let theirs = waiting_in_v_too(&hub);

    let watching = tokio::spawn(hub.clone().watch_pull_requests());
    soon("both waits ending", || ended(&hub, &wait).is_some() && ended(&hub, &theirs).is_some()).await;
    watching.abort();

    assert_eq!(
        (ended(&hub, &wait), ended(&hub, &theirs)),
        (Some(FollowEnd::ChecksPassed), Some(FollowEnd::ChecksPassed))
    );
    let frozen = pull_requests_of(&hub.store.follow(&wait).unwrap()).watch.clone().unwrap();
    assert_eq!(frozen.snapshot.pull_requests.len(), 1, "the ended record keeps the read that ended it");
    let queries: Vec<_> = github.asked().into_iter().filter(|asked| asked.starts_with("post /graphql ")).collect();
    assert_eq!(queries.len(), 2, "{queries:?}");
    assert!(queries.iter().all(|query| query.contains("r0: repository(") && query.contains("r1: repository(")));
    assert!(hub.running_workers().is_empty(), "no worker was started to read them");
}

/// Uses as many groups as a hundred open workspaces would bring.
#[tokio::test]
async fn more_groups_of_follows_than_a_burst_of_reads_are_read_together_all_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let pull_requests = PullRequests::default();
    pull_requests.set(7, PullRequestState::Passed);
    let github = StandIn::with(Script { pull_requests: Some(pull_requests), ..Script::default() }).await;
    let (hub, wait) = waiting_in_w(dir.path(), github.api());
    let mut waits = vec![wait];
    for n in 0..40 {
        let id = WorkspaceId::from(format!("x{n}").as_str());
        hub.store
            .insert_workspace(&workspace(id.as_str()), &crate::store::WorkspacePlacement::local_checkout("/repo"), None)
            .unwrap();
        hub.store.workspace_ready(&id, &format!("/x{n}"), &format!("x{n}").into(), "main").unwrap();
        waits.push(waiting_by(&hub, id, &format!("c{n}")));
    }

    let watching = tokio::spawn(hub.clone().watch_pull_requests());
    soon("every wait ending", || waits.iter().all(|wait| ended(&hub, wait).is_some())).await;
    watching.abort();

    assert!(waits.iter().all(|wait| ended(&hub, wait) == Some(FollowEnd::ChecksPassed)));
    let queries = github.asked().into_iter().filter(|asked| asked.starts_with("post /graphql ")).count();
    assert!(queries <= 4, "{queries} queries");
}

#[tokio::test]
async fn a_read_of_follows_github_fails_says_so_on_them_and_backs_off() {
    let dir = tempfile::tempdir().unwrap();
    let github = StandIn::with(Script { graphql: vec![Answer::status(503, Vec::new())], ..Script::default() }).await;
    let (hub, wait) = waiting_in_w(dir.path(), github.api());

    let watching = tokio::spawn(hub.clone().watch_pull_requests());
    soon("the wait saying it wasn't read", || read_error(&hub, &wait).is_some()).await;
    let schedule = || hub.pull_requests.schedules.lock().get(&WorkspaceId::from("w")).copied();
    soon("its next read being put off", || schedule().is_some_and(|schedule| !schedule.found)).await;
    watching.abort();

    assert_eq!(ended(&hub, &wait), None);
    let schedule = schedule().unwrap();
    assert_eq!(schedule.every, Duration::from_mins(4), "twice the two minutes between reads that worked");
    assert_eq!(schedule.due_at_soonest(), schedule.read_at + Duration::from_mins(4));
}

async fn next_said_of_w(feed: &mut crate::hub::Notices) -> Observed<OwnPullRequestSaid> {
    let next = async {
        loop {
            let notice = Arc::unwrap_or_clone(feed.recv().await.unwrap());
            if let Ok(ObservationNotice::Copy(Observation::WorkspacePullRequest { workspace_id, pull_request, .. })) =
                ObservationNotice::try_from(notice)
                && workspace_id.as_str() == "w"
            {
                return pull_request;
            }
        }
    };
    waiting::task::for_signal("told of it", next).await
}

#[tokio::test]
async fn the_last_of_githubs_limit_is_for_the_person_waiting_even_after_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github(dir.path()).await;
    tokio::spawn(hub.clone().observe_github());
    pull_requests.set(7, PullRequestState::Open);
    // Under the part kept for everything else, as GitHub says as it answers the read following it.
    pull_requests.leave(10);
    let mut feed = hub.subscribe_feed();
    let _following = hub.follow([Followed::Workspace("w".into())]);
    while !matches!(next_said_of_w(&mut feed).await, Observed::Current { .. }) {}
    let asked = github.asked().len();
    pull_requests.set(7, PullRequestState::Passed);

    hub.read_pull_request_after_turn(&"w".into());
    let after_turn = next_said_of_w(&mut feed).await;

    assert_eq!(github.asked().len(), asked, "ending a turn leaves the reserve alone");
    assert!(matches!(after_turn, Observed::AsOf { .. }), "{after_turn:?}");

    let latest = hub.workspace_pull_request("w".into()).await.unwrap().unwrap();
    assert_eq!(latest.pull_request.checks_said().unwrap().counts().passed, 1, "a person waiting can still read");
    while !matches!(next_said_of_w(&mut feed).await, Observed::Current { .. }) {}
    let asked = github.asked().len();

    // Due, as once it's been as long as a followed workspace is read every.
    hub.pull_requests.schedules.lock().remove(&"w".into());

    let watching = tokio::spawn(hub.clone().watch_pull_requests());
    let held_back = next_said_of_w(&mut feed).await;
    watching.abort();

    assert!(matches!(held_back, Observed::AsOf { .. }), "{held_back:?}");
    assert_eq!(github.asked().len(), asked, "held back, so GitHub wasn't asked");
}
