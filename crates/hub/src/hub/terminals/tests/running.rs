use protocol::client::ErrorCode;
use protocol::client::terminals::{TerminalOpen, TerminalTyped};
use protocol::model::{Terminal, WorkspaceId};
use protocol::terminal::{TerminalExit, TerminalSize, Typed};
use protocol::worker::terminals::TerminalStop;
use test_worker::TerminalShows;

use super::worker::TerminalWorker;
use crate::hub::Hub;
use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::tests::terminal_in_w;
use crate::store::tests::another_workspace;

fn blank() -> TerminalShows {
    TerminalShows { size: TerminalSize { cols: 80, rows: 24 }, bytes: Vec::new() }
}

async fn listed(hub: &Hub) -> Vec<Terminal> {
    let mut listed = hub.records_list().await.unwrap().terminals;
    listed.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    listed
}

#[tokio::test]
async fn a_hub_has_the_terminals_of_a_worker_that_runs_some_already() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.worker(&"w".into()).seed_terminal("t".into(), 5, &blank());

    hub.ensure_worker(&"w".into()).await.unwrap();

    let listed = listed(&hub).await;
    let named: Vec<_> = listed.iter().map(|record| (record.id.as_str(), record.opened_at_ms)).collect();
    assert_eq!(named, [("t", 5)]);
    assert!(hub.open_terminal(&"t".into()).is_ok());
}

/// Its shells may run on, so nothing says they've gone until the worker lists them again or is known to have gone.
#[tokio::test]
async fn terminals_stay_while_their_worker_isnt_connected() {
    let dir = tempfile::tempdir().unwrap();
    let running = TerminalWorker::running(dir.path()).await;
    let opened = running.open().await;

    running.loses_its_connection().await;
    let hub = &running.hub;
    let typed = TerminalTyped { id: "t".into(), typed: Typed::Text { text: "ls".into() } };
    let refused = hub.terminal_typed(typed).err().map(|e| e.code);
    let meanwhile = listed(hub).await;
    hub.terminals_lost(&"w".into()).await;

    assert_eq!(refused, Some(ErrorCode::Unavailable));
    assert_eq!(meanwhile, [opened]);
    assert_eq!(listed(hub).await, []);
}

#[tokio::test]
async fn the_list_of_a_worker_that_dials_again_replaces_what_the_hub_had() {
    let dir = tempfile::tempdir().unwrap();
    let running = TerminalWorker::running(dir.path()).await;
    let kept = running.open().await;
    running.worker.seed_terminal("again".into(), 5, &blank());
    running.worker.seed_terminal("ended".into(), 5, &blank());
    waiting::task::wait("each to have a record", || running.hub.terminals.count() == 3).await;

    running.loses_its_connection().await;
    let exit = TerminalExit { code: Some(0) };
    running.worker.end_terminal(&"ended".into(), exit);
    running.worker.end_terminal(&"again".into(), exit);
    running.worker.seed_terminal("again".into(), 6, &blank());
    running.worker.seed_terminal("new".into(), 7, &blank());
    running.worker.dial_again().await;

    let named = |listed: &[Terminal]| -> Vec<_> {
        listed.iter().map(|record| (record.id.to_string(), record.opened_at_ms)).collect()
    };
    let now = ["again", "new", "t"].map(String::from).into_iter().zip([6, 7, kept.opened_at_ms]).collect::<Vec<_>>();
    let listed = waiting::task::wait_ok_async(|| async {
        let listed = listed(&running.hub).await;
        if named(&listed) == now { Ok(listed) } else { Err(format!("{listed:?}")) }
    })
    .await;
    assert_eq!(listed[2], kept, "one that ran on keeps its record");
}

/// Its ID is a client's choice, so two workspaces can come to have the same one.
#[tokio::test]
async fn another_workspace_can_neither_take_nor_end_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let [ours, theirs] = ["w", "v"].map(WorkspaceId::from);
    another_workspace(&hub.store, "v");
    hub.store.workspace_ready(&theirs, "/v", &"birch".into(), "main").unwrap();
    let opened = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    hub.ensure_worker(&theirs).await.unwrap();
    let (our_worker, their_worker) = (asked.worker(&ours), asked.worker(&theirs));

    let refused = hub.terminal_open(TerminalOpen { workspace_id: theirs, ..terminal_in_w("t") }).await;
    their_worker.seed_terminal("t".into(), 5, &blank());
    waiting::task::wait("their shell to be ended", || !their_worker.asked::<TerminalStop>().is_empty()).await;
    their_worker.end_terminal(&"t".into(), TerminalExit { code: Some(0) });
    // The hub hears of this one after the end of the other.
    their_worker.seed_terminal("u".into(), 6, &blank());
    waiting::task::wait("their next terminal", || hub.open_terminal(&"u".into()).is_ok()).await;

    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert_eq!(listed(&hub).await[0], opened);
    assert!(our_worker.asked::<TerminalStop>().is_empty());
}
