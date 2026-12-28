use client_core::{Hub, Introduction};
use protocol::terminal::{MOST_TEXT_BYTES, RowNumber, TerminalSize, TerminalTextReply};
use protocol::worker::terminals::TerminalText;
use test_hub::{TestHub, WorkerAnswer};
use tokio::sync::oneshot;

#[test]
fn a_copy_never_finishes_if_an_unread_page_is_gone_or_late() {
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
        waiting::thread::wait("terminal screen", || {
            open.take_frame().is_some_and(|frame| frame.rows.last().unwrap().text() == "end")
        });
    };
    screen();
    open.select_all();
    let all = open.selected_text().recv_timeout(waiting::LIMIT).unwrap();
    assert!(all.len() > MOST_TEXT_BYTES);
    assert_eq!(all, output.replace('\r', ""));

    let worker = hub.connected_worker(&workspace);
    let (later, second) = flume::unbounded();
    worker.on(move |asked: &TerminalText| {
        if asked.range.from.row == RowNumber::new(0) {
            return None;
        }
        let (answer, held) = oneshot::channel();
        later.send((asked.clone(), answer)).unwrap();
        Some(WorkerAnswer::Later(held))
    });

    // The rows go before their page is read, then the page comes only once the client has connected again.
    for reconnect in [false, true] {
        let copy = open.selected_text();
        let (asked, answer) = second.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(asked.terminal, id);
        assert!(!asked.rectangle);
        let mut page = None;
        if reconnect {
            let _ = open.take_frame();
            client.carry_on_to(&connect());
            screen();
            let numbering = asked.numbering;
            page = Some(TerminalTextReply { numbering, text: "late".into(), rest: None, joins: false });
        }
        answer.send(Ok(page)).unwrap();
        assert!(
            matches!(copy.recv_timeout(waiting::LIMIT), Err(flume::RecvTimeoutError::Disconnected)),
            "reconnect = {reconnect}"
        );
    }
    assert!(!original.is_disconnected());
}

#[test]
fn an_invalid_continuation_cannot_complete_a_copy() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("pine"), "oak");
    let id = hub.terminal(&workspace, TerminalSize { cols: 20, rows: 4 }, b"first\r\nlast");
    let client = Hub::caught_up_on(&hub.connector_with_seven()(&"desktop".into()).unwrap());
    let open = client.open_terminal(&id);
    waiting::thread::wait("terminal screen", || open.take_frame().is_some());
    open.select_all();
    let worker = hub.connected_worker(&workspace);
    worker.on(|asked: &TerminalText| {
        if asked.range.from == asked.range.to {
            return None;
        }
        let page = TerminalTextReply {
            numbering: asked.numbering,
            text: "first".into(),
            rest: Some(asked.range.to),
            joins: false,
        };
        Some(WorkerAnswer::Now(Ok(Some(page))))
    });

    assert!(matches!(open.selected_text().recv_timeout(waiting::LIMIT), Err(flume::RecvTimeoutError::Disconnected)));
    assert_eq!(hub.asked().count("Terminals.text"), 1);
}
