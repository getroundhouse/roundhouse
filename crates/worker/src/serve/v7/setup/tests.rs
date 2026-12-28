use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use protocol::model::SetupAttempt;
use protocol::worker::RepoSource;
use protocol::worker::setup::{SetupOutcome, SetupRefused, SetupWorkspace};
use tokio::sync::watch;

use super::super::super::State;
use super::super::super::tests::config;
use super::runs::SetupRuns;
use super::script::until_stopped;
#[cfg(unix)]
use crate::serve::tests::recorded_pid;

const FIRST: SetupAttempt = SetupAttempt(1);
const SECOND: SetupAttempt = SetupAttempt(2);

fn state(dir: &Path) -> Arc<State> {
    process::testing::repository_with_a_commit(&dir.join("workspace"));
    Arc::new(State::new(config(dir), watch::channel(None).1))
}

fn running(dir: &Path, script: &str) -> SetupWorkspace {
    let path = dir.join("workspace").to_str().unwrap().to_owned();
    SetupWorkspace {
        script: Some(script.into()),
        source: RepoSource::Checkout { path: path.clone() },
        path,
        env: vec![],
    }
}

#[tokio::test]
async fn an_attempt_asked_for_again_runs_once_and_another_waits_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let held = "echo ran >> ran; while [ ! -e go ]; do sleep 0.05; done; exit 3";

    let first = SetupRuns::start(&state, FIRST, running(dir.path(), held));
    let again = SetupRuns::start(&state, FIRST, running(dir.path(), held));
    let other = SetupRuns::start(&state, SECOND, running(dir.path(), "true"));
    std::fs::write(dir.path().join("workspace/go"), "").unwrap();
    let ended = state.setup.ended(FIRST).await;
    let once_ended = SetupRuns::start(&state, FIRST, running(dir.path(), held));

    assert_eq!((first, again, other, once_ended), (Ok(()), Ok(()), Err(SetupRefused::Busy), Ok(())));
    assert_eq!(ended, SetupOutcome::Exited(3));
    assert_eq!(std::fs::read_to_string(dir.path().join("workspace/ran")).unwrap(), "ran\n");
    assert_eq!(SetupRuns::start(&state, SECOND, running(dir.path(), "true")), Ok(()));
    assert_eq!(state.setup.ended(SECOND).await, SetupOutcome::Exited(0));
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_ends_the_script_and_what_it_started_and_no_other_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    SetupRuns::start(&state, SECOND, running(dir.path(), "sleep 30 & echo $! > started; wait")).unwrap();
    let started = recorded_pid(&dir.path().join("workspace/started")).await;

    state.setup.cancel(FIRST);
    let another_s = process::testing::is_running(started);
    state.setup.cancel(SECOND);
    let ended = state.setup.ended(SECOND).await;

    assert!(another_s, "cancelling another attempt stopped this one");
    assert_eq!(ended, SetupOutcome::Stopped);
    waiting::task::wait("what the script started to exit", || !process::testing::is_running(started)).await;
}

#[cfg(unix)]
#[tokio::test]
async fn ending_waits_for_the_script_to_go_and_lets_no_other_start() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    SetupRuns::start(&state, FIRST, running(dir.path(), "echo $$ > leader; sleep 30")).unwrap();
    let leader = recorded_pid(&dir.path().join("workspace/leader")).await;

    state.setup.end().await.unwrap();

    assert!(!process::testing::is_running(leader));
    assert_eq!(SetupRuns::start(&state, SECOND, running(dir.path(), "true")), Err(SetupRefused::Closed));
    state.setup.end().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_script_and_what_it_started_are_killed_once_their_grace_is_up() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("workspace")).unwrap();
    let (worktree, log) = (dir.path().join("workspace"), dir.path().join("log"));
    let script = "trap '' TERM; (while :; do sleep 30; done) & echo $! > started; while :; do sleep 30; done";
    let given = crate::testing::given();
    let leader = OnceLock::new();
    let (stop, stopping) = watch::channel(false);
    let ran = crate::setup::run_script(&given, script, &worktree, &[], &log, |pid| leader.set(pid).unwrap());

    let (ended, started) = tokio::join!(until_stopped(ran, &leader, stopping, Duration::ZERO), async {
        let started = recorded_pid(&dir.path().join("workspace/started")).await;
        stop.send_replace(true);
        started
    });

    assert_eq!(ended.unwrap(), SetupOutcome::Stopped);
    waiting::task::wait("what ignored the signal to exit", || !process::testing::is_running(started)).await;
}

#[tokio::test]
async fn a_script_stopped_before_it_starts_never_runs() {
    let stopping = watch::channel(true).1;

    let ended = until_stopped(std::future::pending(), &OnceLock::new(), stopping, Duration::ZERO).await;

    assert_eq!(ended.unwrap(), SetupOutcome::Stopped);
}
