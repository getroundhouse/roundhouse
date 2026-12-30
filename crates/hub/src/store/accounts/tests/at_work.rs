use hub_scheduling::testing::{idle, running};
use protocol::worker::executions::{Execution, Foreground, WorkerEvent};

use super::*;
use crate::store::Creation;
use crate::store::tests::new_chat;

#[test]
fn only_open_chats_on_the_hubs_login_for_an_account_on_a_turn_now_are_at_work_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = |id: &str, login: &str, execution: Execution| {
        store.create_chat(&new_chat(id, "w"), Creation::Seed).unwrap().unwrap();
        store.account_made(&login.into()).unwrap();
        store.assign_chat_account(&id.into(), &login.into()).unwrap();
        store.hears(id, WorkerEvent::ExecutionChanged(Box::new(execution)));
    };
    chat("running", "work", running());
    chat("asking", "work", Execution { foreground: Foreground::WaitingApproval { turn: 1 }, ..running() });
    chat("idle", "work", idle());
    chat("closed", "work", running());
    store.closes("closed", true);
    chat("personal", "personal", running());
    store.meets_its_worker("s");
    let ambient = AgentAccount { id: Some("work".into()), logged_in: true, ..Default::default() };
    store.launched_under(&"s".into(), &ambient).unwrap();

    let at_work = store.at_work_on_accounts().unwrap();

    let expected = [(AccountId::from("work"), 2), (AccountId::from("personal"), 1)].into_iter().collect();
    assert_eq!(at_work, expected);
}
