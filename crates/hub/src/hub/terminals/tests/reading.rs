use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::terminals::TerminalFit;
use protocol::terminal::{
    Bounds, MOST_ROWS, MOST_TEXT_BYTES, Numbering, RowNumber, TerminalBounds, TerminalBoundsReply, TerminalPoint,
    TerminalRange, TerminalRows, TerminalRowsReply, TerminalSize, TerminalText, TerminalTextReply,
};
use protocol::worker::{WorkerRequest, WorkerResponse};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout};

use crate::hub::tests::{hub_with_worktree, serving, terminal_in_w};
use crate::worker_link::{Answer, WorkerLink};

const AT: TerminalPoint = TerminalPoint { row: RowNumber::new(40), col: 3 };

#[tokio::test]
async fn the_ends_of_a_line_and_its_text_are_asked_of_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        if let WorkerRequest::TerminalBounds(asked) = &request {
            assert_eq!((asked.terminal.as_str(), asked.at, asked.of), ("t", AT, Bounds::Line));
            let range = Some(TerminalRange { from: asked.at, to: TerminalPoint { col: 9, ..asked.at } });
            return Some(Ok(WorkerResponse::TerminalBounds(TerminalBoundsReply { numbering: asked.numbering, range })));
        }
        if let WorkerRequest::TerminalText(asked) = &request {
            assert!(asked.rectangle);
            let text = format!("from {}", asked.range.from.row.get());
            let reply = TerminalTextReply { numbering: asked.numbering, text, rest: None, joins: false };
            return Some(Ok(WorkerResponse::TerminalText(reply)));
        }
        Some(Ok(retained(&request)))
    });
    serving(&hub, &link);
    hub.terminal_open(terminal_in_w("t")).await.unwrap();

    let numbering = Numbering::new(2);
    let bounds =
        hub.terminal_bounds(TerminalBounds { id: "t".into(), numbering, at: AT, of: Bounds::Line }).await.unwrap();
    let range = bounds.range.unwrap();
    let request = TerminalText { id: "t".into(), numbering, range, rectangle: true };
    let selection = hub.terminal_selection(request, None).await.unwrap().unwrap();

    assert_eq!((bounds.numbering, range.to.col), (numbering, 9));
    assert_eq!(selection.page.text, "from 40");
}

#[tokio::test(start_paused = true)]
async fn a_read_the_worker_doesnt_answer_fails_after_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        (!matches!(request, WorkerRequest::TerminalRows(_))).then_some(Ok(WorkerResponse::Ok))
    });
    serving(&hub, &link);
    hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let began = Instant::now();

    let asked = TerminalRows { id: "t".into(), numbering: Numbering::new(2), from: RowNumber::new(40), count: 10 };
    let failed = timeout(Duration::from_mins(1), hub.terminal_rows(asked)).await.expect("a time limit").unwrap_err();

    assert_eq!(failed.code, ErrorCode::Worker);
    let waited = began.elapsed();
    assert!(waited >= Duration::from_secs(10) && waited < Duration::from_secs(11), "{waited:?}");
}

#[tokio::test(start_paused = true)]
async fn a_fit_the_worker_doesnt_answer_fails_after_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        (!matches!(request, WorkerRequest::TerminalFit(_))).then_some(Ok(WorkerResponse::Ok))
    });
    serving(&hub, &link);
    hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let began = Instant::now();

    let size = TerminalSize { cols: 100, rows: 30 };
    let fit = TerminalFit { id: "t".into(), size, numbering: Numbering::new(2), keep: vec![AT] };
    let queued = hub.terminal_fit(fit).await.unwrap();
    let failed = timeout(Duration::from_mins(1), queued).await.expect("a time limit").unwrap_err();

    let waited = began.elapsed();
    assert_eq!(failed.code, ErrorCode::Worker);
    assert!(waited >= Duration::from_secs(10) && waited < Duration::from_secs(11), "{waited:?}");
}

#[tokio::test]
async fn a_history_page_is_bounded_and_cannot_follow_a_reused_id() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (sent, mut asked) = mpsc::unbounded_channel();
    let link = WorkerLink::answering_in_time(move |request| {
        if let WorkerRequest::TerminalRows(rows) = request {
            let (reply, later) = oneshot::channel();
            sent.send((rows, reply)).unwrap();
            return Some(Answer::Later(later));
        }
        Some(Answer::Now(Ok(crate::hub::tests::taken(&request))))
    });
    serving(&hub, &link);
    let shell = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let numbering = Numbering::new(2);
    let mut request = TerminalRows { id: shell.id.clone(), numbering, from: RowNumber::new(u64::MAX), count: u32::MAX };
    assert_eq!(hub.terminal_rows(request.clone()).await.unwrap_err().code, ErrorCode::InvalidRequest);
    request.from = AT.row;
    let (result, ()) = tokio::join!(hub.terminal_rows(request), async {
        let (rows, reply) = waiting::task::for_signal("terminal rows request", asked.recv()).await.unwrap();
        assert_eq!(rows.count, MOST_ROWS);
        hub.terminal_ended(&shell.id, link.id).await;
        let replacement = hub.terminal_open(terminal_in_w("t")).await.unwrap();
        assert_ne!(replacement.rev, shell.rev);
        let page = TerminalRowsReply { numbering, first: AT.row, top: AT.row, from: AT.row, rows: Vec::new() };
        reply.send(Ok(WorkerResponse::TerminalRows(page))).unwrap();
    });
    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn the_hub_refuses_an_oversize_selection_page() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let link = WorkerLink::answering(|request| {
        if let WorkerRequest::TerminalText(asked) = request {
            return Some(Ok(WorkerResponse::TerminalText(TerminalTextReply {
                numbering: asked.numbering,
                text: "a".repeat(MOST_TEXT_BYTES + 1),
                rest: None,
                joins: false,
            })));
        }
        Some(Ok(retained(&request)))
    });
    serving(&hub, &link);
    let shell = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let range = TerminalRange { from: AT, to: AT };
    let request = TerminalText { id: shell.id, numbering: Numbering::new(2), range, rectangle: false };
    assert_eq!(hub.terminal_selection(request, None).await.unwrap_err().code, ErrorCode::Worker);
}

fn retained(request: &WorkerRequest) -> WorkerResponse {
    let WorkerRequest::TerminalRows(check) = request else { return crate::hub::tests::taken(request) };
    let first = check.from;
    WorkerResponse::TerminalRows(TerminalRowsReply {
        numbering: check.numbering,
        first,
        top: first,
        from: first,
        rows: Vec::new(),
    })
}
