use std::sync::Arc;
use std::time::Duration;

use client_core::{Hub, Introduction};
use protocol::terminal::{MOST_TEXT_BYTES, RowNumber, TerminalRowsReply, TerminalSize, TerminalTextReply};
use protocol::worker::{WorkerRequest, WorkerResponse};
use test_hub::{TestHub, WorkerAnswer};
use tokio::sync::oneshot;

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn a_copy_never_finishes_with_a_page_from_another_numbering_or_connection() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let line = "x".repeat(70);
    let output = format!("{line}\r\n").repeat(1_000) + "end";
    let id = hub.terminal(&workspace, TerminalSize { cols: 80, rows: 24 }, output.as_bytes());
    let connect = || hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();
    let original = connect();
    let client = Hub::caught_up_on(&original);
    let open = client.open_terminal(&id);
    let screen = || {
        waiting::thread::until(WAIT, "terminal screen", || {
            open.take_frame().is_some_and(|frame| frame.rows.last().unwrap().text() == "end")
        });
    };
    screen();
    open.select_all();
    let all = open.selected_text().recv_timeout(WAIT).unwrap();
    assert!(all.len() > MOST_TEXT_BYTES);
    assert_eq!(all, output.replace('\r', ""));

    // Even if the second page is still intact, the first row can be gone by the time the worker checks it.
    let worker = hub.connected_worker(&workspace);
    worker.on_request(Arc::new(evict_before_second_page));
    assert!(
        matches!(open.selected_text().recv_timeout(WAIT), Err(flume::RecvTimeoutError::Disconnected)),
        "evicted row"
    );

    let (later, second) = flume::unbounded();
    worker.on_request(Arc::new(move |request| {
        let WorkerRequest::TerminalText(asked) = request else { return None };
        if asked.range.from.row == RowNumber::new(0) {
            return None;
        }
        let (answer, held) = oneshot::channel();
        later.send((asked.clone(), answer)).unwrap();
        Some(WorkerAnswer::Later(held))
    }));

    for reconnect in [false, true] {
        let copy = open.selected_text();
        let (asked, answer) = second.recv_timeout(WAIT).unwrap();
        assert_eq!(asked.terminal, id);
        assert!(!asked.rectangle);
        let mut page = TerminalTextReply { numbering: asked.numbering, text: String::new(), rest: None, joins: false };
        if reconnect {
            let _ = open.take_frame();
            client.carry_on_to(&connect());
            screen();
            page.text = "late".into();
        } else {
            page.numbering = asked.numbering.next();
        }
        answer.send(Ok(WorkerResponse::TerminalText(page))).unwrap();
        assert!(
            matches!(copy.recv_timeout(WAIT), Err(flume::RecvTimeoutError::Disconnected)),
            "stale page, reconnect = {reconnect}"
        );
    }
    assert!(!original.is_disconnected());
    assert_eq!(hub.asked().count("terminal_text"), 0);
}

fn evict_before_second_page(request: &WorkerRequest) -> Option<WorkerAnswer> {
    let WorkerRequest::TerminalRows(check) = request else { return None };
    if check.count != 0 || check.from == RowNumber::new(0) {
        return None;
    }
    let first = RowNumber::new(1);
    let reply = TerminalRowsReply {
        numbering: check.numbering,
        first,
        top: RowNumber::new(977),
        from: check.from,
        rows: Vec::new(),
    };
    Some(WorkerAnswer::Now(Ok(WorkerResponse::TerminalRows(reply))))
}

#[test]
fn an_invalid_continuation_or_a_renumbered_reply_on_six_cannot_complete_a_copy() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("pine"), "oak");
    let id = hub.terminal(&workspace, TerminalSize { cols: 20, rows: 4 }, b"first\r\nlast");
    let client = Hub::caught_up_on(&hub.connect("desktop").unwrap());
    let open = client.open_terminal(&id);
    waiting::thread::until(WAIT, "terminal screen", || open.take_frame().is_some());
    open.select_all();
    let worker = hub.connected_worker(&workspace);
    for renumbered in [false, true] {
        worker.on_request(Arc::new(move |request| {
            let WorkerRequest::TerminalText(asked) = request else { return None };
            if asked.range.from == asked.range.to {
                return None;
            }
            let page = TerminalTextReply {
                numbering: if renumbered { asked.numbering.next() } else { asked.numbering },
                text: "first".into(),
                rest: (!renumbered).then_some(asked.range.to),
                joins: false,
            };
            Some(WorkerAnswer::Now(Ok(WorkerResponse::TerminalText(page))))
        }));
        assert!(
            matches!(open.selected_text().recv_timeout(WAIT), Err(flume::RecvTimeoutError::Disconnected)),
            "invalid page on six, renumbered = {renumbered}"
        );
    }
    assert_eq!(hub.asked().count("terminal_text"), 2);
}
