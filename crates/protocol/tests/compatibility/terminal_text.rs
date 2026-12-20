use protocol::terminal::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalPoint, TerminalRange, TerminalTextReply,
};
use protocol::worker::{self, WorkerRequest, WorkerResponse};

use crate::worker_calls::{answered, asked};

fn point(row: u64, col: u16) -> TerminalPoint {
    TerminalPoint { row: RowNumber::new(row), col }
}

const RANGE: TerminalRange = TerminalRange {
    from: TerminalPoint { row: RowNumber::new(40), col: 3 },
    to: TerminalPoint { row: RowNumber::new(41), col: 9 },
};

#[test]
fn what_a_hub_asks_of_a_workers_terminal_cells_keeps_its_form() {
    let bounds = worker::TerminalBounds {
        terminal: "t".into(),
        numbering: Numbering::new(2),
        at: point(40, 3),
        of: Bounds::Line,
    };
    asked(
        WorkerRequest::TerminalBounds(bounds),
        r#"{"method":"terminal_bounds","terminal":"t","numbering":2,"at":{"row":40,"col":3},"of":"line"}"#,
    );
    let text =
        worker::TerminalText { terminal: "t".into(), numbering: Numbering::new(2), range: RANGE, rectangle: false };
    asked(
        WorkerRequest::TerminalText(text),
        concat!(
            r#"{"method":"terminal_text","terminal":"t","numbering":2,"#,
            r#""range":{"from":{"row":40,"col":3},"to":{"row":41,"col":9}}}"#,
        ),
    );
}

#[test]
fn what_a_worker_answers_of_a_terminals_cells_keeps_its_form() {
    let found = TerminalBoundsReply { numbering: Numbering::new(2), range: Some(RANGE) };
    let none = TerminalBoundsReply { numbering: Numbering::new(3), range: None };
    let page =
        TerminalTextReply { numbering: Numbering::new(2), text: "ab".into(), rest: Some(point(41, 0)), joins: true };
    let last = TerminalTextReply { numbering: Numbering::new(2), text: "c".into(), rest: None, joins: false };

    let found_form =
        r#"{"result":"terminal_bounds","numbering":2,"range":{"from":{"row":40,"col":3},"to":{"row":41,"col":9}}}"#;
    let none_form = r#"{"result":"terminal_bounds","numbering":3}"#;
    let page_form = r#"{"result":"terminal_text","numbering":2,"text":"ab","rest":{"row":41,"col":0},"joins":true}"#;
    let last_form = r#"{"result":"terminal_text","numbering":2,"text":"c"}"#;
    answered(WorkerResponse::TerminalBounds(found), found_form);
    answered(WorkerResponse::TerminalBounds(none), none_form);
    answered(WorkerResponse::TerminalText(page), page_form);
    answered(WorkerResponse::TerminalText(last), last_form);
}

#[test]
fn ends_a_newer_peer_asks_for_still_read_and_copied_text_is_left_out_of_debug() {
    let read = serde_json::from_str::<Bounds>(r#""paragraph""#).unwrap();
    let copied = TerminalTextReply { numbering: Numbering::new(2), text: "s3cret".into(), rest: None, joins: false };

    assert_eq!(read, Bounds::Unknown);
    assert!(!format!("{copied:?}").contains("s3cret"), "{copied:?}");
}
