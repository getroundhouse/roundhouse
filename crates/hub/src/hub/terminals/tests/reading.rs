use protocol::client::ErrorCode;
use protocol::terminal::{
    Bounds, MOST_ROWS, MOST_TEXT_BYTES, Numbering, RowNumber, TerminalBounds, TerminalBoundsReply, TerminalPoint,
    TerminalRange, TerminalRows, TerminalRowsReply, TerminalText, TerminalTextReply,
};
use protocol::worker::terminals as worker;
use test_worker::WorkerAnswer;
use tokio::sync::{mpsc, oneshot};
use waiting::task::for_signal;

use super::worker::TerminalWorker;

const AT: TerminalPoint = TerminalPoint { row: RowNumber::new(40), col: 3 };
const NUMBERING: Numbering = Numbering::new(2);

fn text(text: &str) -> TerminalTextReply {
    TerminalTextReply { numbering: NUMBERING, text: text.into(), rest: None, joins: false }
}

fn a_cell() -> TerminalText {
    TerminalText { id: "t".into(), numbering: NUMBERING, range: TerminalRange { from: AT, to: AT }, rectangle: true }
}

#[tokio::test]
async fn the_ends_of_a_line_and_its_text_are_asked_of_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::with_terminal(dir.path()).await;
    let range = TerminalRange { from: AT, to: TerminalPoint { col: 9, ..AT } };
    let found = TerminalBoundsReply { numbering: NUMBERING, range: Some(range) };
    let answer = found.clone();
    worker.on(move |_: &worker::TerminalBounds| Some(WorkerAnswer::Now(Ok(answer.clone()))));
    worker.on(|_: &worker::TerminalText| Some(WorkerAnswer::Now(Ok(Some(text("line"))))));

    let asked = TerminalBounds { id: "t".into(), numbering: NUMBERING, at: AT, of: Bounds::Line };
    let bounds = hub.terminal_bounds(asked).await;
    let selection = hub.terminal_selection(TerminalText { range, ..a_cell() }, None).await.unwrap().unwrap();

    assert_eq!(bounds, Ok(found));
    assert_eq!(selection.page.text, "line");
    let terminal = "t".into();
    let asked = worker::TerminalBounds { terminal, numbering: NUMBERING, at: AT, of: Bounds::Line };
    assert_eq!(worker.asked::<worker::TerminalBounds>(), [asked]);
    let asked = worker::TerminalText { terminal: "t".into(), numbering: NUMBERING, range, rectangle: true };
    assert_eq!(worker.asked::<worker::TerminalText>(), [asked]);
}

#[tokio::test]
async fn a_history_page_is_bounded_and_cannot_follow_a_reused_id() {
    let dir = tempfile::tempdir().unwrap();
    let running = TerminalWorker::with_terminal(dir.path()).await;
    let (hub, (sent, mut asked)) = (&running.hub, mpsc::unbounded_channel());
    running.worker.on(move |rows: &worker::TerminalRows| {
        let (reply, later) = oneshot::channel();
        sent.send((rows.clone(), reply)).unwrap();
        Some(WorkerAnswer::Later(later))
    });
    let page = |from| TerminalRows { id: "t".into(), numbering: NUMBERING, from, count: u32::MAX };

    let past_the_end = hub.terminal_rows(page(RowNumber::new(u64::MAX))).await;
    let (result, ()) = tokio::join!(hub.terminal_rows(page(AT.row)), async {
        let (rows, reply) = for_signal("terminal rows request", asked.recv()).await.unwrap();
        assert_eq!(rows.count, MOST_ROWS);
        running.exits(0);
        running.until_closed().await;
        running.open().await;
        let (first, rows) = (AT.row, Vec::new());
        reply.send(Ok(TerminalRowsReply { numbering: NUMBERING, first, top: first, from: first, rows })).unwrap();
    });

    assert_eq!(past_the_end.map_err(|e| e.code), Err(ErrorCode::InvalidRequest));
    assert_eq!(result.map_err(|e| e.code), Err(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_selection_is_lost_with_its_rows_or_its_shell_and_an_oversize_page_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let running = TerminalWorker::with_terminal(dir.path()).await;
    let TerminalWorker { hub, worker } = &running;
    let before = hub.terminals.record(&"t".into()).unwrap();
    worker.on(|_: &worker::TerminalText| Some(WorkerAnswer::Now(Ok(None))));

    let rows_gone = hub.terminal_selection(a_cell(), Some(before.rev)).await;
    running.exits(0);
    running.until_closed().await;
    running.open().await;
    let asked = worker.asked::<worker::TerminalText>().len();
    let shell_gone = hub.terminal_selection(a_cell(), Some(before.rev)).await;
    assert_eq!(worker.asked::<worker::TerminalText>().len(), asked, "the new shell was asked");
    worker.on(|_: &worker::TerminalText| Some(WorkerAnswer::Now(Ok(Some(text(&"a".repeat(MOST_TEXT_BYTES + 1)))))));
    let oversize = hub.terminal_selection(a_cell(), None).await;

    assert_eq!((rows_gone, shell_gone), (Ok(None), Ok(None)));
    assert_eq!(oversize.map_err(|e| e.code), Err(ErrorCode::Worker));
}
