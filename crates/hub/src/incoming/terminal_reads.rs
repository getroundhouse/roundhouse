use client_endpoint::{ClientKey, Route};
use protocol::terminal::{RowNumber, TerminalTextReply};
use protocol::worker::terminals::TerminalText;
use test_worker::WorkerAnswer;
use tokio::time::timeout;

use super::client_seven::{Listener, WITHIN};
use crate::hub::TerminalWorker;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_application_copies_a_selection_only_while_its_rows_and_its_shell_are_there() {
    let dir = tempfile::tempdir().unwrap();
    let running = TerminalWorker::running(dir.path()).await;
    let shell = running.open().await;
    let TerminalWorker { hub, worker } = &running;
    running.writes("first\r\nlast");
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), hub, &key).await;
    let paired = listener.paired();
    let runtime = tokio::runtime::Handle::current();
    let window =
        client_core::OnHub::connect(move || client_dial::connect(&runtime, &paired, &key, Route::Any, "desktop"));
    waiting::task::until(WITHIN, "hub records", || window.hub().caught_up()).await;
    let feed = window.hub().records().unwrap();
    let _held = feed.follow_terminals(&shell.workspace_id);
    waiting::task::until(WITHIN, "terminal records", || {
        feed.snapshot().terminals(&shell.workspace_id) == std::slice::from_ref(&shell)
    })
    .await;
    let open = window.hub().open_terminal(&shell.id);
    let first = || open.take_frame().filter(|frame| frame.rows[0].text() == "first").ok_or("the terminal's picture");
    waiting::task::until_ok(WITHIN, first).await;
    let copied = async || timeout(WITHIN, open.selected_text().recv_async()).await.unwrap();

    open.select_all();
    worker.on(|_: &TerminalText| Some(WorkerAnswer::Now(Ok(None))));
    assert!(copied().await.is_err(), "a partial copy would replace the clipboard");
    worker.on(|asked: &TerminalText| {
        assert_eq!(asked.range.from.row, RowNumber::new(0));
        let (numbering, text) = (asked.numbering, "first\nlast".into());
        Some(WorkerAnswer::Now(Ok(Some(TerminalTextReply { numbering, text, rest: None, joins: false }))))
    });
    assert_eq!(copied().await.unwrap(), "first\nlast");

    running.exits(0);
    waiting::task::until(WITHIN, "terminal exit", || open.ended()).await;
    running.until_closed().await;
    running.open().await;
    assert!(copied().await.is_err(), "copied from a new shell");
    drop((open, window));
    listener.close().await;
}
