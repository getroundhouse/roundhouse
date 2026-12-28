use protocol::client::{ApiError, ErrorCode};
use protocol::terminal::{
    MOST_KEPT_POINTS, Numbering, RowNumber, TerminalFitReply, TerminalPoint, TerminalRange, TerminalSize,
};
use protocol::worker::terminals::{TerminalFit, TerminalText};

use super::harness::{SIZE, Worker, refused, row_of};

pub(super) async fn fit(
    worker: &Worker,
    size: TerminalSize,
    numbering: Numbering,
    keep: Vec<TerminalPoint>,
) -> Result<TerminalFitReply, ApiError> {
    worker.terminals.fit(TerminalFit { terminal: "t".into(), size, numbering, keep })?.await
}

/// The hub is sent a picture in the new numbering though the program writes nothing, as `cat` doesn't. The same size
/// again starts no new numbering.
#[tokio::test]
async fn a_cell_kept_through_a_new_size_is_the_same_character_in_the_new_numbering() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    worker.type_in("t", "echo mar''ker; cat");
    shown.until_pictures(|pictures| row_of(pictures, "marker").is_some()).await;
    let (numbering, row, col) = row_of(&shown.pictures, "marker").unwrap();
    let k = TerminalPoint { row, col: col + 3 };

    let wider = TerminalSize { cols: SIZE.cols + 20, rows: SIZE.rows };
    let TerminalFitReply { numbering: after, kept } = fit(&worker, wider, numbering, vec![k]).await.unwrap();
    let kept = kept[0].unwrap();
    let range = TerminalRange { from: kept, to: kept };
    let text = TerminalText { terminal: "t".into(), numbering: after, range, rectangle: false };
    let copied = worker.terminals.text(text).await.unwrap().unwrap();
    shown
        .until_pictures(|pictures| pictures.iter().any(|(picture, _)| picture.numbering == after && picture.whole))
        .await;
    let again = fit(&worker, wider, after, vec![kept]).await;

    assert_ne!(after, numbering);
    assert_eq!(copied.text, "k");
    assert_eq!(again, Ok(TerminalFitReply { numbering: after, kept: vec![Some(kept)] }));
    worker.finish().await;
}

#[tokio::test]
async fn a_new_size_reaches_the_program_the_workers_copy_and_the_hub() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    let size = TerminalSize { cols: 120, rows: 40 };

    fit(&worker, size, Numbering::new(0), vec![]).await.unwrap();
    shown.until_pictures(|pictures| pictures.iter().any(|(picture, _)| picture.size == size && picture.whole)).await;
    worker.type_in("t", "stty size");
    // The answer is `ESC[40;120R`, read as it comes, with the escape made printable.
    worker.type_in(
        "t",
        r"stty -echo -icanon; printf '\033[999;999H\033[6n'; dd bs=1 count=9 2>/dev/null | tr '\033' E; stty sane",
    );

    shown.until("40 120").await;
    shown.until("E[40;120R").await;
    worker.finish().await;
}

/// More cells than any screen shows would only cost the worker memory.
#[tokio::test]
async fn a_size_with_no_cells_or_too_many_or_a_fit_that_keeps_too_much_is_refused() {
    let worker = Worker::new();
    let none = TerminalSize { cols: 0, rows: 24 };
    let too_many = TerminalSize { cols: TerminalSize::MOST.cols + 1, rows: 24 };
    let at = TerminalPoint { row: RowNumber::new(0), col: 0 };

    let started = worker.start("t", worker.dir(), none).await;
    let listed = worker.listed().running;
    let mut shown = worker.open("t").await;
    let resized = fit(&worker, too_many, Numbering::new(0), vec![]).await;
    let kept = fit(&worker, SIZE, Numbering::new(0), vec![at; MOST_KEPT_POINTS + 1]).await;
    worker.type_in("t", "stty size");

    assert!(refused(&started, ErrorCode::InvalidRequest), "{started:?}");
    assert_eq!(listed, []);
    assert!(refused(&resized, ErrorCode::InvalidRequest), "{resized:?}");
    assert!(refused(&kept, ErrorCode::InvalidRequest), "{kept:?}");
    shown.until(&format!("{} {}", SIZE.rows, SIZE.cols)).await;
    worker.finish().await;
}
