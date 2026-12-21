//! Spacing tests pause tokio's clock only across the spacing interval and resume real time before talking to GitHub's
//! stand-in.

use std::time::Duration;

use github::PullRequestState;

use super::super::*;
use super::reading::{counts, known, queries};
use crate::hub::tests::hub_on_github_timed;
use crate::timers::Timers;

/// Agents' reads spaced far enough apart that paused tokio time can step cleanly up to and past the boundary.
const SPACED: Timers = Timers { agent_spacing: Duration::from_secs(60), ..Timers::FOR_TESTS };

/// Advances paused tokio time to just before `w`'s next spaced read, checks GitHub was not asked early, then steps
/// past the spacing deadline and resumes real time for the stand-in HTTP call.
async fn step_across_spacing(
    hub: &Hub,
    github: &github::StandIn,
    asked_before: usize,
    after_due_minus_one: impl FnOnce(),
) {
    let due = hub.pull_requests.schedules.lock().get(&"w".into()).unwrap().read_at + hub.timers.agent_spacing;
    tokio::time::advance(
        due.saturating_duration_since(tokio::time::Instant::now()).saturating_sub(Duration::from_secs(1)),
    )
    .await;
    after_due_minus_one();
    assert_eq!(
        hub.pull_requests.spacing_waiters.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "read was not held inside agent_spacing"
    );
    assert_eq!(queries(github).len(), asked_before, "asked GitHub before agent_spacing elapsed");
    tokio::time::advance(Duration::from_secs(1) + Duration::from_millis(5)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        hub.pull_requests.spacing_waiters.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "read was still held after agent_spacing elapsed"
    );
    tokio::time::resume();
}

#[tokio::test]
async fn an_agent_asking_again_soon_after_a_read_waits_for_its_own_read() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github_timed(dir.path(), &SPACED).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.pull_request_for_agent(&"w".into()).await.unwrap();
    let asked_before = queries(&github).len();
    pull_requests.set(7, PullRequestState::Passed);

    tokio::time::pause();
    let again = tokio::spawn({
        let hub = hub.clone();
        async move { hub.pull_request_for_agent(&"w".into()).await }
    });
    step_across_spacing(&hub, &github, asked_before, || {
        assert!(!again.is_finished(), "read again before agent_spacing elapsed");
    })
    .await;

    let again =
        waiting::task::for_signal("the spaced agent read never finished", again).await.unwrap().unwrap().unwrap();
    assert_eq!(counts(&again).passed, 1, "read again, not what the first read found");
}

#[tokio::test]
async fn a_branch_moving_reads_again_no_sooner_than_an_agent_asking_would() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = hub_on_github_timed(dir.path(), &SPACED).await;
    pull_requests.set(7, PullRequestState::Open);
    hub.workspace_pull_request("w".into()).await.unwrap();
    let asked_before = queries(&github).len();
    pull_requests.set(7, PullRequestState::Passed);

    tokio::time::pause();
    hub.read_pull_request_after_move(&"w".into(), When::Always);
    step_across_spacing(&hub, &github, asked_before, || {}).await;

    let hub = &hub;
    waiting::task::wait_ok_async(|| async move {
        let passed = known(hub).map(|pr| counts(&pr).passed);
        if passed == Some(1) { Ok(()) } else { Err(format!("read again, but {passed:?} checks passed")) }
    })
    .await;
}
