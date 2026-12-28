use github::{Answer, PullRequestState, Script, StandIn};
use protocol::fixtures::{pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{CheckState, PullRequestNumber, Standing};
use protocol::worker::StartFollow;

use super::*;
use crate::hub::tests::{hub_on_github, hub_reading_github, hub_with_worktree};

/// A read that failed with `code`, on `affected`, about none of them in particular.
fn unread(code: ErrorCode, message: &str, affected: &[PullRequestNumber]) -> Unread {
    Unread { error: ApiError::new(code, message), about: None, affected: affected.to_vec() }
}

fn follow(id: &str) -> Follow {
    Follow { told_by: ToldBy::Prompt, ..pull_request_wait(id) }
}

fn request(call: &str) -> StartFollow {
    StartFollow {
        pull_requests: pull_requests_of(&pull_request_wait("a")).watch.clone().unwrap().requested,
        until: PullRequestWaitUntil::RequiredChecks,
        timeout_seconds: None,
        call: Some(call.into()),
        key: call.into(),
    }
}

/// Read by the hub from GitHub, which answers the first start's read and then can't be reached.
#[tokio::test]
async fn explicit_follows_follow_remote_reads_and_failed_starts_leave_existing_follows() {
    let dir = tempfile::tempdir().unwrap();
    let mut answers = Answer::pull_request_read(7, false);
    answers.push(Answer::status(503, Vec::new()));
    let github = StandIn::with(Script { graphql: answers, ..Script::default() }).await;
    let hub = hub_reading_github(dir.path(), github.api());
    let started = hub.start_pull_request_follow(&"w".into(), "s".into(), request("first")).await.unwrap();

    let again = hub.start_pull_request_follow(&"w".into(), "s".into(), request("first")).await.unwrap();
    let failed = hub.start_pull_request_follow(&"w".into(), "s".into(), request("second")).await;

    assert_eq!(again, started);
    let watch = pull_requests_of(&started.follow).watch.as_ref().unwrap();
    assert_eq!(watch.snapshot.repository.name_with_owner, "example/project");
    assert_eq!(watch.snapshot.pull_requests[0].checks_said().unwrap().checks[0].state, CheckState::Pending);
    assert_eq!(failed.unwrap_err().code, ErrorCode::Worker);
    let kept: Vec<_> = hub.store.remote_follows().unwrap().into_iter().map(|follow| hub.as_read(follow)).collect();
    assert_eq!(kept, [started.follow]);
    assert_eq!(hub.store.get_session(&"s".into()).unwrap().session.follows.len(), 1);
    let asked = github.asked();
    assert!(asked.iter().all(|asked| asked.contains("authorization: bearer a-token\r\n")), "{asked:?}");
}

/// GitHub cancels a run of a workflow for another on the same commit, as when a stack's branches are pushed together.
#[tokio::test]
async fn a_cancelled_runs_failed_checks_leave_the_required_ones_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Replaced);

    let started = hub.start_pull_request_follow(&"w".into(), "s".into(), request("first")).await.unwrap();

    assert_eq!(started.follow.ended, None);
    let pr = &pull_requests_of(&started.follow).watch.as_ref().unwrap().snapshot.pull_requests[0];
    let checks = pr.checks_said().unwrap();
    let states: Vec<_> = checks.checks.iter().map(|check| (check.name.as_str(), check.required, check.state)).collect();
    assert_eq!(states, [("build", false, CheckState::Pending), ("checks", true, CheckState::Pending)]);
    assert!(matches!(Standing::on_github_alone(pr.said(), Some(checks)), Standing::ChecksRunning(_)));
}

#[tokio::test]
async fn an_outage_or_lost_access_keeps_the_last_snapshot_and_the_follow_going() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let follow = follow("a");
    hub.seed_wait(follow.clone()).await.unwrap();
    let repository = pull_requests_of(&follow).watch.as_ref().unwrap().snapshot.repository.clone();

    hub.remote_follows_failed(&"w".into(), Some(&repository), unread(ErrorCode::Worker, "offline", &[])).await;
    let outage = hub.as_read(hub.store.follow(&follow.id).unwrap());
    let told_of_the_outage = hub.store.news_in("s").len();
    for _ in 0..2 {
        let lost = unread(ErrorCode::Unavailable, "access lost", &[]);
        hub.remote_follows_failed(&"w".into(), Some(&repository), lost).await;
    }
    let lost = hub.as_read(hub.store.follow(&follow.id).unwrap());

    let read = |follow: &Follow| pull_requests_of(follow).watch.clone().unwrap();
    for (follow, error) in [(&outage, "offline"), (&lost, "access lost")] {
        assert_eq!((follow.ended, read(follow).read_error.as_deref()), (None, Some(error)));
    }
    assert_eq!([read(&outage).snapshot, read(&lost).snapshot], [read(&follow).snapshot, read(&follow).snapshot]);
    let told = hub.store.news_in("s");
    assert_eq!((told_of_the_outage, told.len()), (0, 1), "that access is lost, once");
}

#[tokio::test]
async fn a_shared_reads_pr_access_failure_is_told_by_each_follow_on_it_and_no_unrelated_one() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let a = follow("a");
    let mut b = follow("b");
    pull_requests_of_mut(&mut b).number = 9;
    let watch = pull_requests_of_mut(&mut b).watch.as_mut().unwrap();
    watch.requested =
        protocol::model::PullRequestSelection::try_from(vec![PullRequestNumber::try_from(9).unwrap()]).unwrap();
    watch.snapshot.pull_requests = vec![protocol::fixtures::pull_request(9)];
    // On the same pull request as `a`, with none of what it read kept, as a wait from before facets has.
    let mut c = follow("c");
    pull_requests_of_mut(&mut c).watch.as_mut().unwrap().snapshot.pull_requests.clear();
    let repository = pull_requests_of(&a).watch.as_ref().unwrap().snapshot.repository.clone();
    hub.store.start_follow(&a).unwrap();
    hub.store.start_follow(&b).unwrap();
    hub.store.start_follow(&c).unwrap();

    let seven = [PullRequestNumber::try_from(7).unwrap()];
    hub.remote_follows_failed(
        &"w".into(),
        Some(&repository),
        unread(ErrorCode::Unavailable, "PR inaccessible", &seven),
    )
    .await;

    let failure = |follow: &Follow| {
        pull_requests_of(&hub.as_read(hub.store.follow(&follow.id).unwrap())).watch.clone().unwrap().read_error
    };
    let failed = Some("PR inaccessible".to_string());
    assert_eq!([failure(&a), failure(&b), failure(&c)], [failed.clone(), None, failed]);
    let mut told: Vec<_> = hub.store.news_in("s").into_iter().map(|news| news.id.as_str().to_string()).collect();
    told.sort();
    assert_eq!(told, ["follow:a:1", "follow:c:1"], "even one that has read nothing yet");
}
