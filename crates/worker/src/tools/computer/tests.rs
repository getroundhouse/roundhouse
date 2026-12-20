//! Each chat's helper, through `computer-helper-standin`, the helper with pretend apps.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agents::AgentProcess;
use computer::{Action, Failed, Limits};
use process::Program;
use protocol::model::RunId;

use super::chats::Unanswered;
use super::{ComputerHelper, Computers, Lease};
use crate::tools::Caller;

/// As long as a helper takes to exit once its input closes, with room for a busy machine.
const ENDING: Duration = Duration::from_secs(10);

fn computers(records: &Path) -> Arc<Computers> {
    Arc::new(Computers::stand_in(records.to_path_buf()))
}

fn agent(computers: &Arc<Computers>, chat: &str, run: u64) -> (Arc<Caller>, Lease) {
    let caller = Arc::new(Caller::for_a_test(chat));
    let lease = computers.lease(caller.clone(), RunId::new(run));
    lease.started(Arc::new(agents::testing::Process::default()));
    (caller, lease)
}

fn open() -> Action {
    open_app("TextEdit")
}

/// Opening `held` and a folder holds the action until the test says to answer, and an app called `exit` exits the
/// helper, as the stand-in says.
fn open_app(app: &str) -> Action {
    Action::Open { app: app.to_owned(), files: Vec::new() }
}

const OPENED: &str = "Opened TextEdit";

/// Each helper's record, by the number it was started with, so one replaced is told from the one before.
fn records(dir: &Path) -> Vec<String> {
    named(dir, |name| name.rsplit('-').next().unwrap().to_owned())
}

/// The chat of each helper running.
fn chats_with_helpers(dir: &Path) -> Vec<String> {
    named(dir, |name| name.split('-').nth(1).unwrap().to_owned())
}

fn named(dir: &Path, part: impl Fn(&str) -> String) -> Vec<String> {
    let names = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name());
    let mut parts: Vec<String> = names.map(|name| part(&name.to_string_lossy())).collect();
    parts.sort();
    parts
}

async fn until_records(dir: &Path, wanted: &[&str]) {
    waiting::task::until(ENDING, format!("the helpers' records came to {wanted:?}"), || records(dir) == wanted).await;
}

#[tokio::test]
async fn a_chat_has_one_helper_from_its_first_action_until_its_agent_ends() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (chat, lease) = agent(&computers, "s", 1);

    let before = records(dir.path());
    let first = computers.act(&chat, open()).await.unwrap();
    let second = computers.act(&chat, open()).await.unwrap();
    let while_running = records(dir.path());
    drop(lease);
    until_records(dir.path(), &[]).await;
    let after = computers.act(&chat, open()).await;

    assert_eq!(before, Vec::<String>::new(), "none until the chat first uses an app");
    assert_eq!((first.summary.as_str(), second.summary.as_str()), (OPENED, OPENED));
    assert_eq!(while_running, ["0.pid"]);
    assert!(matches!(after, Err(Unanswered::NotRunning)), "a chat with no agent can't use apps");
}

#[tokio::test]
async fn a_launch_can_discover_tools_before_spawn_but_only_a_live_agent_can_use_its_helper() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let caller = Arc::new(Caller::for_a_test("s"));
    let failed = computers.lease(caller.clone(), RunId::new(4));
    let token = failed.token();
    assert!(Arc::ptr_eq(&computers.caller_for(&token).unwrap(), &caller));
    assert!(matches!(computers.act(&caller, open()).await, Err(Unanswered::NotRunning)));
    drop(failed);
    assert!(computers.caller_for(&token).is_none());

    let caller = Arc::new(Caller::for_a_test("s"));
    let lease = computers.lease(caller.clone(), RunId::new(5));
    let process = Arc::new(agents::testing::Process::default());
    lease.started(process.clone());
    assert_eq!(computers.run(&caller), Some(RunId::new(5)));
    assert!(computers.caller_for(&lease.token()).is_some());
    process.stop().await;
    assert!(process.is_gone());
    assert!(computers.caller_for(&lease.token()).is_none());
    assert!(matches!(computers.act(&caller, open()).await, Err(Unanswered::NotRunning)));
    assert!(records(dir.path()).is_empty());
}

#[tokio::test]
async fn a_helper_that_ended_is_replaced_by_the_chats_next_action() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (chat, _lease) = agent(&computers, "s", 1);

    let crashed = computers.act(&chat, open_app("exit")).await;
    let next = computers.act(&chat, open()).await;

    assert!(crashed.is_err(), "the helper exited without answering");
    assert_eq!(next.unwrap().summary, OPENED);
    until_records(dir.path(), &["1.pid"]).await;
}

/// A restarted agent's lease is taken before its last agent's entry goes, so that one's going leaves the new one.
#[tokio::test]
async fn a_restarted_agents_chat_keeps_its_new_helper_as_the_last_agents_lease_goes() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (chat, last) = agent(&computers, "s", 1);
    computers.act(&chat, open()).await.unwrap();

    let (new, _lease) = agent(&computers, "s", 2);
    assert!(computers.caller_for(&last.token()).is_none());
    assert!(matches!(computers.act(&chat, open()).await, Err(Unanswered::NotRunning)));
    assert_eq!(computers.act(&new, open()).await.unwrap().summary, OPENED);
    computers.end(&chat, || true).await;
    drop(last);
    let after = computers.act(&new, Action::Windows { app: None }).await.unwrap();

    assert_eq!(after.text.matches("- window").count(), 1, "{}", after.text);
    until_records(dir.path(), &["1.pid"]).await;
}

#[tokio::test]
async fn two_chats_have_a_helper_each() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (first, _first) = agent(&computers, "first", 1);
    let (second, second_lease) = agent(&computers, "second", 2);

    let (one, other) = tokio::join!(computers.act(&first, open()), computers.act(&second, open()));
    let both = chats_with_helpers(dir.path());
    drop(second_lease);
    waiting::task::until(ENDING, "the second chat's helper ended", || chats_with_helpers(dir.path()) == ["first"])
        .await;
    let after = computers.act(&first, open()).await;

    assert_eq!((one.unwrap().summary.as_str(), other.unwrap().summary.as_str()), (OPENED, OPENED));
    assert_eq!(both, ["first", "second"]);
    assert_eq!(after.unwrap().summary, OPENED, "the other chat's agent ending left this one's helper");
    assert_eq!(records(dir.path()), ["0.pid"]);
}

/// Each holds on the same folder, so both helpers would be running at once if the second call had started one.
#[tokio::test]
async fn two_actions_at_once_start_one_helper() {
    let dir = tempfile::tempdir().unwrap();
    let (records_dir, held) = (dir.path().join("records"), dir.path().join("held"));
    std::fs::create_dir_all(&records_dir).unwrap();
    std::fs::create_dir_all(&held).unwrap();
    let computers = computers(&records_dir);
    let (chat, _lease) = agent(&computers, "s", 1);
    let holding = || open_app(&format!("held {}", held.display()));

    let answering = async {
        waiting::task::until(ENDING, "the helper was asked", || held.join("asked").exists()).await;
        let while_held = records(&records_dir);
        std::fs::write(held.join("answer"), "").unwrap();
        while_held
    };
    let (one, other, while_held) =
        tokio::join!(computers.act(&chat, holding()), computers.act(&chat, holding()), answering);

    let opened = format!("Opened held {}", held.display());
    assert_eq!((one.unwrap().summary, other.unwrap().summary), (opened.clone(), opened));
    assert_eq!(while_held, ["0.pid"]);
}

#[tokio::test]
async fn ending_a_chats_helper_leaves_its_next_action_to_start_another() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (chat, _lease) = agent(&computers, "s", 1);

    let held = tempfile::tempdir().unwrap();
    let action = open_app(&format!("held {}", held.path().display()));
    let refusal = async {
        waiting::task::until(ENDING, "the helper was asked", || held.path().join("asked").exists()).await;
        tokio::time::timeout(ENDING, computers.end(&chat, || true)).await.expect("the refusal waited for the action");
        std::fs::write(held.path().join("answer"), "").unwrap();
    };
    let (answer, ()) = tokio::join!(computers.act(&chat, action), refusal);
    answer.unwrap();
    until_records(dir.path(), &[]).await;
    let next = computers.act(&chat, open()).await;

    assert_eq!(next.unwrap().summary, OPENED);
    assert_eq!(records(dir.path()), ["1.pid"]);
}

/// A machine can gain what a helper lacked, such as a display an agent started, so a helper that can't use apps isn't
/// kept, and the chat's next action starts another, which can.
#[tokio::test]
async fn a_helper_that_cant_use_apps_says_why_and_the_chats_next_action_starts_another() {
    let dir = tempfile::tempdir().unwrap();
    let display = dir.path().join("display");
    let stand_in = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
    let refusing = ComputerHelper(Program::new(stand_in, ["refuses", "No display", display.to_str().unwrap()]));
    let computers =
        Arc::new(Computers::new(refusing, crate::testing::given(), dir.path().to_path_buf(), Limits::PRODUCT));
    let (chat, _lease) = agent(&computers, "s", 1);

    let refused = computers.act(&chat, open()).await;
    std::fs::write(&display, "").unwrap();
    let next = computers.act(&chat, open()).await;

    assert!(matches!(&refused, Err(Unanswered::Failed(Failed::Refused(why))) if why == "No display"), "{refused:?}");
    assert_eq!(next.unwrap().summary, OPENED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_slot_does_not_retire_queued_actions_but_a_refusal_or_a_new_launch_does() {
    enum Change {
        Busy,
        Refused,
        Replaced,
    }
    for change in [Change::Busy, Change::Refused, Change::Replaced] {
        let dir = tempfile::tempdir().unwrap();
        let computers = computers(dir.path());
        let (chat, lease) = agent(&computers, "s", 1);
        let held = tempfile::tempdir().unwrap();
        let action = open_app(&format!("held {}", held.path().display()));
        let first = computers.act_on(&chat, action, || true);
        let behind = async {
            waiting::task::until(ENDING, "the first action to reach the helper", || held.path().join("asked").exists())
                .await;
            let mut second = std::pin::pin!(computers.act_on(&chat, open(), || true));
            tokio::select! {
                answer = &mut second => panic!("{answer:?}"),
                () = computers.queued.notified() => {}
            }
            let (_busy, _new) = match change {
                Change::Busy => (Some(lease.hold_slot().await), None),
                Change::Refused => {
                    computers.end(&chat, || true).await;
                    (None, None)
                }
                Change::Replaced => (None, Some(agent(&computers, "s", 2))),
            };
            std::fs::write(held.path().join("answer"), "").unwrap();
            tokio::time::timeout(ENDING, second).await.unwrap()
        };
        let (first, second) = tokio::join!(first, behind);
        first.unwrap();
        match change {
            Change::Busy => assert_eq!(second.unwrap().summary, OPENED),
            Change::Refused | Change::Replaced => {
                assert!(matches!(second, Err(Unanswered::Failed(Failed::Withdrawn))), "{second:?}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_requests_share_a_start_and_a_stale_link_cannot_use_or_retire_that_helper() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (chat, lease) = agent(&computers, "s", 1);
    let call = || computers.act_on(&chat, open(), || true);
    let (a, b) = tokio::join!(call(), call());
    assert_eq!((a.unwrap().summary, b.unwrap().summary), (OPENED.to_owned(), OPENED.to_owned()));
    assert_eq!(records(dir.path()), ["0.pid"]);

    let slot = lease.hold_slot().await;
    let current = Arc::new(AtomicBool::new(true));
    let original = current.clone();
    let mut stale = std::pin::pin!(computers.act_on(&chat, open(), move || original.load(Ordering::SeqCst)));
    let mut end = std::pin::pin!(computers.end(&chat, || current.load(Ordering::SeqCst)));
    tokio::select! {
        biased;
        answer = &mut stale => panic!("{answer:?}"),
        () = &mut end => panic!("the refusal skipped the lock"),
        () = std::future::ready(()) => {}
    }
    current.store(false, Ordering::SeqCst);
    drop(slot);
    assert!(matches!(stale.await, Err(Unanswered::Disconnected)));
    end.await;
    assert_eq!(call().await.unwrap().summary, OPENED);
    assert_eq!(records(dir.path()), ["0.pid"]);
}
