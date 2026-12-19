use std::sync::Arc;
use std::time::Duration;

use client_core::{Hub, Introduction};
use protocol::terminal::{MOST_TEXT_BYTES, RowNumber, TerminalRowsReply, TerminalSize, TerminalTextReply};
use protocol::worker::{WorkerRequest, WorkerResponse};
use test_hub::{TestHub, WorkerAnswer};
use tokio::sync::oneshot;

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn a_copy_never_finishes_if_an_unread_page_is_clipped_or_stale() {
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

    let worker = hub.connected_worker(&workspace);
    let failures = [false, true].map(|renumbered| {
        worker.on_request(Arc::new(move |request| second_page_retention(request, renumbered)));
        open.selected_text().recv_timeout(WAIT).err()
    });
    let refused = Some(flume::RecvTimeoutError::Disconnected);
    assert_eq!(failures, [refused, refused], "the second page was clipped or renumbered");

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

fn second_page_retention(request: &WorkerRequest, renumbered: bool) -> Option<WorkerAnswer> {
    let WorkerRequest::TerminalRows(check) = request else { return None };
    if check.count != 0 || check.from == RowNumber::new(0) {
        return None;
    }
    let (first, numbering) =
        if renumbered { (check.from, check.numbering.next()) } else { (check.from.plus(1), check.numbering) };
    let reply = TerminalRowsReply { numbering, first, top: RowNumber::new(977), from: first, rows: Vec::new() };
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
