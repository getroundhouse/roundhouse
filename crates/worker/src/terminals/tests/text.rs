use protocol::terminal::{Bounds, Numbering, TerminalPoint, TerminalRange};
use protocol::worker::terminals::{TerminalBounds, TerminalText};

use super::harness::{Worker, row_of};

#[tokio::test]
async fn a_word_is_found_and_copied_by_its_rows_number() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    worker.type_in("t", "echo hel''lo world");
    shown.until_pictures(|pictures| row_of(pictures, "hello world").is_some()).await;
    let (numbering, row, col) = row_of(&shown.pictures, "hello world").unwrap();

    let at = TerminalPoint { row, col: col + 8 };
    let bounds = TerminalBounds { terminal: "t".into(), numbering, at, of: Bounds::Word };
    let range = worker.terminals.bounds(bounds).await.unwrap().range.unwrap();
    let text = TerminalText { terminal: "t".into(), numbering, range, rectangle: false };
    let copied = worker.terminals.text(text).await.unwrap().unwrap();

    let word = TerminalRange { from: TerminalPoint { row, col: col + 6 }, to: TerminalPoint { row, col: col + 10 } };
    assert_eq!(range, word);
    assert_eq!((copied.text.as_str(), copied.rest), ("world", None));
    worker.finish().await;
}

/// What's left of a selection isn't what was selected.
#[tokio::test]
async fn text_whose_rows_have_another_numbering_or_have_gone_isnt_copied() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;
    worker.type_in("t", "echo sel''ected");
    shown.until_pictures(|pictures| row_of(pictures, "selected").is_some()).await;
    let (numbering, row, col) = row_of(&shown.pictures, "selected").unwrap();
    let at = TerminalPoint { row, col };
    let text = |numbering| {
        let range = TerminalRange { from: at, to: at };
        worker.terminals.text(TerminalText { terminal: "t".into(), numbering, range, rectangle: false })
    };

    let selected = text(numbering).await.unwrap();
    let another = text(Numbering::new(u64::MAX)).await.unwrap();
    worker.type_in("t", r"printf '\033[3J\033[2J\033[H'; seq 1 100; printf '\033[3Jcle''ared\n'");
    shown.until("cleared").await;
    let cleared = text(numbering).await.unwrap();

    assert_eq!(selected.map(|copied| copied.text), Some("s".into()));
    assert_eq!((another, cleared), (None, None));
    worker.finish().await;
}
