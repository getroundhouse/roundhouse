use std::path::Path;
use std::time::Duration;

use process::ProcessRecord;
use process::testing::WholeEnvironment;

use super::{Failed, Helper, Limits};
use crate::lines::Action;

const STAND_IN: &str = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");

fn command(dir: &Path, mode: &[&str]) -> std::process::Command {
    let mut command = WholeEnvironment::for_a_test(&dir.join("home")).command(STAND_IN);
    command.args(mode);
    command
}

async fn start(dir: &Path, name: &str, mode: &[&str], limits: Limits) -> Result<Helper, Failed> {
    Helper::start(command(dir, mode), limits, Some(dir.join(format!("{name}.pid")))).await
}

fn open(app: &str) -> Action {
    Action::Open { app: app.to_owned(), files: Vec::new() }
}

/// An app the stand-in opens only once there's an `answer` in `folder`, making `asked` there when it's given it.
fn held_in(folder: &Path) -> Action {
    open(&format!("held {}", folder.display()))
}

#[tokio::test]
async fn a_helper_that_doesnt_answer_is_ended_at_its_limit_and_another_chats_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits { action: Duration::from_secs(2), ..Limits::PRODUCT };
    let held_up = start(dir.path(), "held-up", &["ready"], limits).await.unwrap();
    let other = start(dir.path(), "other", &["ready"], Limits::PRODUCT).await.unwrap();
    let record = ProcessRecord::read(&dir.path().join("held-up.pid")).unwrap();

    let hanging = held_up.act(open("hang"));
    tokio::pin!(hanging);
    let opened = tokio::select! {
        hung = &mut hanging => panic!("the other chat waited for the one held up, which got {hung:?}"),
        opened = other.act(open("TextEdit")) => opened,
    };
    let hung = hanging.await;

    assert_eq!(opened.unwrap().summary, "Opened TextEdit");
    assert!(matches!(hung, Err(Failed::Unanswered(limit)) if limit == limits.action), "{hung:?}");
    waiting::task::wait("the helper held up to exit", || held_up.is_gone() && !record.is_running()).await;
    assert!(matches!(held_up.act(open("TextEdit")).await, Err(Failed::Gone)));
    assert!(!dir.path().join("held-up.pid").exists(), "its record outlived it");
}

#[tokio::test]
async fn a_helper_that_doesnt_start_is_ended_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits { start: Duration::from_secs(1), ..Limits::PRODUCT };
    let path = dir.path().join("helper.pid");

    let starting = tokio::spawn(Helper::start(command(dir.path(), &["silent"]), limits, Some(path.clone())));
    waiting::task::wait("the helper to be recorded", || path.exists()).await;
    let record = ProcessRecord::read(&path).unwrap();
    let started = starting.await.unwrap();

    assert!(matches!(&started, Err(Failed::Unanswered(limit)) if *limit == limits.start), "{:?}", started.err());
    waiting::task::wait("the helper to exit", || !record.is_running()).await;
    assert!(!path.exists(), "its record outlived it");
}

#[tokio::test]
async fn an_abandoned_action_leaves_the_next_its_own_answer() {
    let dir = tempfile::tempdir().unwrap();
    let helper = std::sync::Arc::new(start(dir.path(), "helper", &["ready"], Limits::PRODUCT).await.unwrap());
    let held = held_in(dir.path());

    let asking = tokio::spawn({
        let helper = helper.clone();
        async move { helper.act(held).await }
    });
    waiting::task::wait("the helper to be asked to open", || dir.path().join("asked").exists()).await;
    asking.abort();
    std::fs::write(dir.path().join("answer"), "").unwrap();
    let listed = helper.act(Action::Windows { app: None }).await;

    assert_eq!(listed.unwrap().summary, "Listed the windows");
}

#[tokio::test]
async fn an_action_given_up_on_before_its_turn_is_never_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first"), dir.path().join("second"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    // So that if it's asked, it's answered at once, and the test sees it was rather than waiting on it.
    std::fs::write(second.join("answer"), "").unwrap();
    let helper = std::sync::Arc::new(start(dir.path(), "helper", &["ready"], Limits::PRODUCT).await.unwrap());

    let held = held_in(&first);

    let asking = tokio::spawn({
        let helper = helper.clone();
        async move { helper.act(held).await }
    });
    waiting::task::wait("the helper to be asked the first", || dir.path().join("first/asked").exists()).await;
    // Polled once so it is queued behind the first, then dropped before its turn.
    {
        let mut given_up = std::pin::pin!(helper.act(held_in(&second)));
        let polled = given_up.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        assert!(polled.is_pending(), "the second was answered before the first: {polled:?}");
    }
    let ready = first.join("answer");
    let withdrawn = helper.enqueue(held_in(&second), move || !ready.exists());
    std::fs::write(dir.path().join("first/answer"), "").unwrap();
    let first_answer = asking.await.unwrap();
    let listed = helper.act(Action::Windows { app: None }).await;

    assert!(matches!(withdrawn.await, Err(Failed::Withdrawn)));
    assert_eq!(first_answer.unwrap().summary, format!("Opened held {}", first.display()));
    assert_eq!(listed.unwrap().summary, "Listed the windows");
    assert!(!second.join("asked").exists(), "the helper was asked what its caller gave up on");
}

#[tokio::test]
async fn a_helper_that_cant_use_apps_says_why_and_goes() {
    let dir = tempfile::tempdir().unwrap();

    let started = start(dir.path(), "helper", &["refuses", "No Accessibility"], Limits::PRODUCT).await;

    assert!(matches!(&started, Err(Failed::Refused(why)) if why == "No Accessibility"), "{:?}", started.err());
    assert!(!dir.path().join("helper.pid").exists(), "its record outlived it");
}

#[tokio::test]
async fn a_helper_that_exits_fails_the_action_it_had_and_each_after() {
    let dir = tempfile::tempdir().unwrap();
    let helper = start(dir.path(), "helper", &["ready"], Limits::PRODUCT).await.unwrap();

    let crashed = helper.act(open("exit")).await;

    assert!(matches!(crashed, Err(Failed::Gone)), "{crashed:?}");
    waiting::task::wait("the helper to exit", || helper.is_gone()).await;
    assert!(matches!(helper.act(open("TextEdit")).await, Err(Failed::Gone)));
}

#[tokio::test]
async fn a_helper_dropped_exits_as_its_input_closes() {
    let dir = tempfile::tempdir().unwrap();
    // Far past the wait below, so a helper that goes only when it's killed at its limit fails the test.
    let limits = Limits { end: waiting::LIMIT * 10, ..Limits::PRODUCT };
    let helper = start(dir.path(), "helper", &["ready"], limits).await.unwrap();
    let record = ProcessRecord::read(&dir.path().join("helper.pid")).unwrap();

    drop(helper);

    waiting::task::wait("the helper to exit", || !record.is_running()).await;
    waiting::task::wait("its record to be removed", || !dir.path().join("helper.pid").exists()).await;
}
