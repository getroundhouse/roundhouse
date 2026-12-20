use github::{Answer, PullRequestState, Script, StandIn};
use protocol::fixtures::{pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{CheckState, PullRequestNumber, Standing};

use super::*;
use crate::hub::tests::{hub_on_github, hub_reading_github, hub_with_worktree};

/// A read that failed with `code`, on `affected`, about none of them in particular.
fn unread(code: ErrorCode, message: &str, affected: &[PullRequestNumber]) -> Unread {
    Unread { error: ApiError::new(code, message), about: None, affected: affected.to_vec() }
}

fn request(call: &str) -> StartPullRequestWait {
    StartPullRequestWait {
        pull_requests: pull_requests_of(&pull_request_wait("a")).watch.clone().unwrap().requested,
        until: PullRequestWaitUntil::RequiredChecks,
        timeout_seconds: None,
        call: Some(call.into()),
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
    let started = hub.start_remote_wait(&"w".into(), "s".into(), request("first")).await.unwrap();

    let again = hub.start_remote_wait(&"w".into(), "s".into(), request("first")).await.unwrap();
    let failed = hub.start_remote_wait(&"w".into(), "s".into(), request("second")).await;

    assert_eq!(again, started);
    let watch = pull_requests_of(&started.wait).watch.as_ref().unwrap();
    assert_eq!(watch.snapshot.repository.name_with_owner, "example/project");
    assert_eq!(watch.snapshot.pull_requests[0].checks_said().unwrap().checks[0].state, CheckState::Pending);
    assert_eq!(failed.unwrap_err().code, ErrorCode::Worker);
    let kept: Vec<_> = hub.store.remote_follows().unwrap().into_iter().map(|follow| hub.as_read(follow)).collect();
    assert_eq!(kept, [started.wait]);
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

    let started = hub.start_remote_wait(&"w".into(), "s".into(), request("first")).await.unwrap();

    assert_eq!(started.wait.ended, None);
    let pr = &pull_requests_of(&started.wait).watch.as_ref().unwrap().snapshot.pull_requests[0];
    let checks = pr.checks_said().unwrap();
    let states: Vec<_> = checks.checks.iter().map(|check| (check.name.as_str(), check.required, check.state)).collect();
    assert_eq!(states, [("build", false, CheckState::Pending), ("checks", true, CheckState::Pending)]);
    assert!(matches!(Standing::on_github_alone(pr.said(), Some(checks)), Standing::ChecksRunning(_)));
}

#[tokio::test]
async fn outages_keep_the_last_snapshot_and_access_loss_ends_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let follow = pull_request_wait("a");
    hub.start_follow(follow.clone()).await.unwrap();
    let change = crate::store::SessionChange { queue_held: Some(true), ..crate::store::SessionChange::default() };
    hub.store
        .append(
            &"s".into(),
            None,
            &protocol::event::EventBody::Notice {
                level: protocol::event::NoticeLevel::Info,
                message: "held".into(),
                subagent: None,
            },
            None,
            None,
            Some(change),
        )
        .unwrap();
    let repository = pull_requests_of(&follow).watch.as_ref().unwrap().snapshot.repository.clone();

    hub.remote_follows_failed(&"w".into(), Some(&repository), unread(ErrorCode::Worker, "offline", &[])).await;
    let pending = hub.as_read(hub.store.follow(&follow.id).unwrap());
    assert_eq!(pending.ended, None);
    assert_eq!(
        pull_requests_of(&pending).watch.as_ref().unwrap().snapshot,
        pull_requests_of(&follow).watch.as_ref().unwrap().snapshot
    );
    hub.remote_follows_failed(&"w".into(), Some(&repository), unread(ErrorCode::Unavailable, "access lost", &[])).await;

    let ended = hub.store.follow(&follow.id).unwrap();
    assert_eq!(ended.ended.unwrap().how, FollowEnd::Unavailable);
    assert_eq!(pull_requests_of(&ended).watch.as_ref().unwrap().read_error.as_deref(), Some("access lost"));
}

#[tokio::test]
async fn a_shared_reads_pr_access_failure_ends_each_follow_on_it_and_no_unrelated_one() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let a = pull_request_wait("a");
    let mut b = pull_request_wait("b");
    pull_requests_of_mut(&mut b).number = 9;
    let watch = pull_requests_of_mut(&mut b).watch.as_mut().unwrap();
    watch.requested =
        protocol::model::PullRequestSelection::try_from(vec![PullRequestNumber::try_from(9).unwrap()]).unwrap();
    watch.snapshot.pull_requests = vec![protocol::fixtures::pull_request(9)];
    // On the same pull request as `a`, with none of what it read kept, as a wait from before facets has.
    let mut c = pull_request_wait("c");
    pull_requests_of_mut(&mut c).watch.as_mut().unwrap().snapshot.pull_requests.clear();
    let repository = pull_requests_of(&a).watch.as_ref().unwrap().snapshot.repository.clone();
    hub.store.start_follow(&a).unwrap();
    hub.store.start_follow(&b).unwrap();
    hub.store.start_follow(&c).unwrap();
    let change = crate::store::SessionChange { queue_held: Some(true), ..crate::store::SessionChange::default() };
    hub.store
        .append(
            &"s".into(),
            None,
            &protocol::event::EventBody::Notice {
                level: protocol::event::NoticeLevel::Info,
                message: "held".into(),
                subagent: None,
            },
            None,
            None,
            Some(change),
        )
        .unwrap();

    let seven = [PullRequestNumber::try_from(7).unwrap()];
    hub.remote_follows_failed(
        &"w".into(),
        Some(&repository),
        unread(ErrorCode::Unavailable, "PR inaccessible", &seven),
    )
    .await;

    assert_eq!(hub.store.follow(&a.id).unwrap().ended.unwrap().how, FollowEnd::Unavailable);
    let unread = hub.store.follow(&c.id).unwrap();
    assert_eq!(unread.ended.unwrap().how, FollowEnd::Unavailable, "one that has read nothing yet ends too");
    assert_eq!(pull_requests_of(&unread).watch.clone().unwrap().read_error.as_deref(), Some("PR inaccessible"));
    let untouched = hub.store.follow(&b.id).unwrap();
    assert_eq!(untouched.ended, None);
    assert_eq!(pull_requests_of(&untouched).watch.clone().unwrap().read_error, None);
}
