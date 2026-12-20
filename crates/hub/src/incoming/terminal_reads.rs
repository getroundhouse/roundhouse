use client_endpoint::{ClientKey, Route};
use protocol::dialing::ClientProtocol::{self, V6, V7};
use protocol::terminal::{
    Numbering, PictureSending, RowJson, RowNumber, ScreenState, Shown, Span, TerminalPicture, TerminalRow,
    TerminalRowsReply, TerminalSize, TerminalTextReply,
};
use protocol::worker::{WorkerRequest, WorkerResponse};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::client_seven::{Listener, WITHIN};
use super::raw_control;
use crate::hub::tests::{hub_with_worktree, serving, terminal_in_w};
use crate::worker_link::WorkerLink;

#[tokio::test]
async fn the_application_connection_checks_the_selected_rows_before_returning_text() {
    for protocols in [ClientProtocol::SUPPORTED, &[V6, ClientProtocol::Legacy]] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let (sent, mut watched) = mpsc::unbounded_channel();
        let link = WorkerLink::answering(move |request| {
            if matches!(&request, WorkerRequest::TerminalWatch(watch) if watch.watching) {
                sent.send(()).unwrap();
            }
            Some(Ok(after_eviction(&request)))
        });
        serving(&hub, &link);
        let shell = hub.terminal_open(terminal_in_w("t")).await.unwrap();
        let key = ClientKey::make();
        let listener = Listener::offering(dir.path(), &hub, &key, protocols).await;
        let paired = listener.paired();
        let address = listener.address.clone();
        let seven = protocols.contains(&V7);
        let window = client_core::OnHub::connect(move || {
            let client = if seven {
                client_dial::connect(&paired, &key, Route::Any, "desktop")?
            } else {
                raw_control::connect(&address, &key)?
            };
            assert_eq!(client.application_client().is_some(), seven);
            Ok(client)
        });
        waiting::task::until(WITHIN, "terminal records", || window.hub().caught_up()).await;
        let records = window.hub().records().unwrap().snapshot();
        assert_eq!(records.terminals(&shell.workspace_id), std::slice::from_ref(&shell));
        let open = window.hub().open_terminal(&shell.id);
        timeout(WITHIN, watched.recv()).await.unwrap().unwrap();

        // The worker evicts "first" after Select All. The view learns of it in the second picture.
        for (top, rows) in [(9, ["first", "last"]), (10, ["last", "new"])] {
            hub.terminal_picture(&link, &shell.id, picture(top, rows));
            let frame = waiting::task::until_ok(WITHIN, || {
                open.take_frame().filter(|frame| frame.rows[0].text() == rows[0]).ok_or("terminal picture")
            })
            .await;
            if top == 9 {
                open.select_all();
            } else {
                assert!(frame.rows[0].selected.is_some());
                assert!(frame.rows[1].selected.is_none());
            }
            let result = timeout(WITHIN, open.selected_text().recv_async()).await.unwrap();
            if seven && top == 9 {
                assert!(result.is_err(), "a partial copy would replace the clipboard");
            } else {
                assert_eq!(result.unwrap(), "last");
            }
        }
        hub.terminal_ended(&shell.id, link.id).await;
        waiting::task::until(WITHIN, "terminal exit", || open.ended()).await;
        let replacement = hub.terminal_open(terminal_in_w("t")).await.unwrap();
        assert_ne!(replacement.rev, shell.rev);
        assert!(timeout(WITHIN, open.selected_text().recv_async()).await.unwrap().is_err(), "copied from a new shell");
        drop((open, window));
        listener.close().await;
    }
}

fn picture(top: u64, rows: [&str; 2]) -> TerminalPicture {
    let row = |text: &str| {
        let spans = vec![Span { text: text.into(), ..Span::default() }];
        RowJson::new(&TerminalRow { spans, ..TerminalRow::default() }).unwrap()
    };
    let shown = Shown {
        numbering: Numbering::new(3),
        size: TerminalSize { cols: 8, rows: 2 },
        top: RowNumber::new(top),
        first: RowNumber::new(top),
        rows: rows.map(row).into(),
        cursor: None,
        state: ScreenState::default(),
    };
    PictureSending::default().next(shown, |_| None).unwrap()
}

fn after_eviction(request: &WorkerRequest) -> WorkerResponse {
    if let WorkerRequest::TerminalRows(asked) = request {
        let first = RowNumber::new(10);
        let reply = TerminalRowsReply { numbering: asked.numbering, first, top: first, from: first, rows: Vec::new() };
        return WorkerResponse::TerminalRows(reply);
    }
    if let WorkerRequest::TerminalText(asked) = request {
        assert_eq!(asked.range.to.row, RowNumber::new(10));
        let numbering = asked.numbering;
        return WorkerResponse::TerminalText(TerminalTextReply {
            numbering,
            text: "last".into(),
            rest: None,
            joins: false,
        });
    }
    crate::hub::tests::taken(request)
}
