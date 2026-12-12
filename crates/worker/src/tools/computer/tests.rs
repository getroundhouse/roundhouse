//! Each chat's helper, through `computer-helper-standin`, the helper with pretend apps.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use computer::{Action, Failed, Limits};
use process::Program;
use protocol::model::SessionId;

use super::chats::Unanswered;
use super::{ComputerHelper, Computers};

/// As long as a helper takes to exit once its input closes, with room for a busy machine.
const ENDING: Duration = Duration::from_secs(10);

fn computers(records: &Path) -> Arc<Computers> {
    Arc::new(Computers::stand_in(records.to_path_buf()))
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
    let (computers, chat) = (computers(dir.path()), SessionId::from("s"));
    let lease = computers.lease(&chat);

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
async fn a_helper_that_ended_is_replaced_by_the_chats_next_action() {
    let dir = tempfile::tempdir().unwrap();
    let (computers, chat) = (computers(dir.path()), SessionId::from("s"));
    let _lease = computers.lease(&chat);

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
    let (computers, chat) = (computers(dir.path()), SessionId::from("s"));
    let last = computers.lease(&chat);
    computers.act(&chat, open()).await.unwrap();

    let _new = computers.lease(&chat);
    drop(last);
    let after = computers.act(&chat, open()).await;

    assert_eq!(after.unwrap().summary, OPENED);
    until_records(dir.path(), &["1.pid"]).await;
}

#[tokio::test]
async fn two_chats_have_a_helper_each() {
    let dir = tempfile::tempdir().unwrap();
    let computers = computers(dir.path());
    let (first, second) = (SessionId::from("first"), SessionId::from("second"));
    let (_first, second_lease) = (computers.lease(&first), computers.lease(&second));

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
    let (computers, chat) = (computers(&records_dir), SessionId::from("s"));
    let _lease = computers.lease(&chat);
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
    let (computers, chat) = (computers(dir.path()), SessionId::from("s"));
    let _lease = computers.lease(&chat);

    computers.act(&chat, open()).await.unwrap();
    computers.end(&chat).await;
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
    let chat = SessionId::from("s");
    let _lease = computers.lease(&chat);

    let refused = computers.act(&chat, open()).await;
    std::fs::write(&display, "").unwrap();
    let next = computers.act(&chat, open()).await;

    assert!(matches!(&refused, Err(Unanswered::Failed(Failed::Refused(why))) if why == "No display"), "{refused:?}");
    assert_eq!(next.unwrap().summary, OPENED);
}
