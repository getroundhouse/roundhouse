use protocol::client::terminals::{TerminalClose, TerminalOpen};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::RecordKey;
use protocol::terminal::TerminalExit;
use protocol::worker::terminals::{TerminalStart, TerminalStop};
use test_worker::{TerminalShows, WorkerAnswer};
use tokio::sync::{mpsc, oneshot};
use waiting::task::for_signal;

use super::worker::TerminalWorker;
use crate::hub::tests::terminal_in_w as open;
use crate::hub::{Hub, Notices};

async fn next(feed: &mut Notices) -> HubNotice {
    std::sync::Arc::unwrap_or_clone(for_signal("a notice", feed.recv()).await.unwrap())
}

fn no_pty() -> ApiError {
    ApiError::new(ErrorCode::Worker, "no PTY")
}

/// The terminal opens only once however often it's asked.
#[tokio::test]
async fn a_terminal_opens_in_the_worktree_with_the_workspaces_environment() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    let mut feed = hub.subscribe_feed();

    let opened = hub.terminal_open(open("t")).await.unwrap();
    let again = hub.terminal_open(open("t")).await.unwrap();

    assert_eq!(again, opened);
    let starts = worker.asked::<TerminalStart>();
    assert_eq!(starts.len(), 1, "{starts:?}");
    assert_eq!((starts[0].terminal.as_str(), starts[0].cwd.as_str(), starts[0].size), ("t", "/w", open("t").size));
    assert_eq!(starts[0].opened_at_ms, opened.opened_at_ms, "the worker isn't told when the hub opened it");
    assert!(starts[0].env.iter().any(|(name, value)| name == "CONDUCTOR_WORKSPACE_ID" && value == "w"));
    assert_eq!(next(&mut feed).await, HubNotice::Terminal(opened.clone()));
    let records = hub.records_list().await.unwrap();
    assert_eq!(records.rev, opened.rev, "the terminal's revision isn't from the records' counter");
    assert_eq!(records.terminals, [opened]);
    assert!(hub.status().open_terminals == 1 && !hub.status().is_idle());
}

#[tokio::test]
async fn a_terminal_that_cant_open_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    worker.on(|_: &TerminalStart| Some(WorkerAnswer::Now(Err(no_pty()))));

    let refused = hub.terminal_open(open("t")).await;
    let nowhere = hub.terminal_open(TerminalOpen { workspace_id: "nowhere".into(), ..open("u") }).await;
    let asked = worker.asked::<TerminalStart>().len();
    let unnamed = hub.terminal_open(open("../t")).await;

    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Worker));
    assert!(nowhere.is_err());
    assert_eq!(unnamed.map_err(|e| e.code), Err(ErrorCode::InvalidRequest), "its ID can't name a file");
    assert_eq!(worker.asked::<TerminalStart>().len(), asked, "the worker was asked for one the hub refuses");
    assert_eq!(hub.terminals.count(), 0);
}

#[tokio::test]
async fn a_terminal_asked_for_again_as_it_opens_is_the_same_one() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    let (starting, mut started) = mpsc::unbounded_channel();
    worker.on(move |_: &TerminalStart| {
        let (release, held) = oneshot::channel();
        starting.send(release).unwrap();
        Some(WorkerAnswer::Hold(held))
    });

    let (first, second, ()) = tokio::join!(hub.terminal_open(open("t")), hub.terminal_open(open("t")), async {
        let held = [for_signal("a start", started.recv()).await, for_signal("another", started.recv()).await];
        let elsewhere = hub.terminal_open(TerminalOpen { workspace_id: "v".into(), ..open("t") }).await;
        assert_eq!(elsewhere.map_err(|e| e.code), Err(ErrorCode::Conflict), "its ID is another workspace's");
        assert!(hub.terminals.open_in(&"w".into()), "nothing may take the workspace away meanwhile");
        drop(held);
    });

    let first = first.unwrap();
    assert_eq!(second, Ok(first.clone()));
    assert_eq!(hub.records_list().await.unwrap().terminals, [first]);
}

/// The worker started the shell, though the hub never had its answer.
#[tokio::test]
async fn a_shell_that_runs_though_its_start_failed_has_a_record() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    let running = worker.clone();
    worker.on(move |start: &TerminalStart| {
        let shows = TerminalShows { size: start.size, bytes: Vec::new() };
        running.seed_terminal(start.terminal.clone(), start.opened_at_ms, &shows);
        Some(WorkerAnswer::Now(Err(no_pty())))
    });

    let _ = hub.terminal_open(open("t")).await;

    waiting::task::wait("the shell's record", || hub.terminals.record(&"t".into()).is_some()).await;
    assert!(hub.terminal_open(open("t")).await.is_ok());
}

/// As where the database gives no revision. Nothing would show that the shell runs.
#[tokio::test]
async fn a_shell_that_cant_be_given_a_record_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    hub.store.refuse_revisions();

    let refused = hub.terminal_open(open("t")).await;

    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Internal));
    waiting::task::wait("the shell to be ended", || !worker.asked::<TerminalStop>().is_empty()).await;
    assert_eq!(hub.terminals.count(), 0);
}

#[tokio::test]
async fn closing_a_terminal_ends_its_shell_which_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    let opened = hub.terminal_open(open("t")).await.unwrap();
    worker.on(|_: &TerminalStop| Some(WorkerAnswer::Now(Ok(()))));
    let close = || hub.terminal_close(TerminalClose { id: "t".into() });

    let closed = close().await;
    let meanwhile = hub.records_list().await.unwrap().terminals;
    let mut feed = hub.subscribe_feed();
    worker.end_terminal(&"t".into(), TerminalExit { code: None });

    assert_eq!(closed.unwrap(), opened);
    assert_eq!(meanwhile, std::slice::from_ref(&opened), "listed until its shell has ended");
    let HubNotice::Removed { record, rev } = next(&mut feed).await else { panic!("the terminal wasn't removed") };
    assert_eq!(record, RecordKey::Terminal { id: "t".into() });
    assert!(rev > opened.rev);
    assert_eq!(listed(&hub).await, 0);
    assert_eq!(close().await.map_err(|e| e.code), Err(ErrorCode::NotFound));
}

async fn listed(hub: &Hub) -> usize {
    hub.records_list().await.unwrap().terminals.len()
}
