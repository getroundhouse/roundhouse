use std::collections::HashMap;

use protocol::terminal::{RowJson, TerminalPicture};
use tokio::time::Instant;

use super::harness::{SIZE, Shown, Worker};

fn text(row: &RowJson) -> String {
    row.row().spans.iter().map(|span| span.text.as_str()).collect()
}

fn rows_in(picture: &TerminalPicture) -> usize {
    picture.rows.iter().map(|run| run.rows.len()).sum()
}

/// The screen the hub has from `pictures`, as the text of each row, as of the newest whole one, from the rows sent in
/// its numbering.
fn screen(pictures: &[(TerminalPicture, Instant)]) -> Vec<String> {
    let Some(newest) = pictures.iter().rev().map(|(picture, _)| picture).find(|picture| picture.whole) else {
        return Vec::new();
    };
    let mut rows = HashMap::new();
    for (picture, _) in pictures.iter().filter(|(picture, _)| picture.numbering == newest.numbering) {
        for run in &picture.rows {
            rows.extend((run.from.get()..).zip(&run.rows));
        }
    }
    let numbers = newest.top.get()..newest.top.get() + u64::from(newest.size.rows);
    numbers.map(|number| rows.get(&number).map_or_else(String::new, |row| text(row))).collect()
}

/// What changes is sent a row at a time, as typing changes a screen that doesn't scroll.
#[tokio::test]
async fn a_watched_terminal_is_sent_its_screen_whole_and_then_what_changes() {
    let worker = Worker::new();
    worker.start("t", worker.dir(), SIZE).await.unwrap();
    worker.type_in("t", "echo be''fore");

    let mut shown = worker.shown("t");
    // The end of a row, since what the shell echoed of the first command can share the first line's row.
    shown.until_pictures(|pictures| screen(pictures).iter().any(|row| row.ends_with("before"))).await;
    worker.type_in("t", "echo af''ter");
    shown.until_pictures(|pictures| screen(pictures).iter().any(|row| row == "after")).await;

    let (first, after) = shown.pictures.split_first().unwrap();
    assert!(first.0.whole && first.0.cursor.is_some() && first.0.state.is_some(), "{first:?}");
    assert_eq!(rows_in(&first.0), usize::from(SIZE.rows));
    // The line typed, what it wrote, and the next prompt, any of which a machine's long name can wrap onto two rows.
    let few = usize::from(SIZE.rows) / 4;
    assert!(!after.is_empty() && after.iter().all(|(picture, _)| rows_in(picture) <= few), "{after:?}");
    worker.finish().await;
}

/// It lacks all that the last one was sent.
#[tokio::test]
async fn whoever_reads_a_screen_next_takes_over_from_a_whole_picture() {
    let worker = Worker::new();
    let mut last = worker.open("t").await;
    worker.type_in("t", "echo be''fore");
    last.until("before").await;

    let mut shown = worker.shown("t");
    last.until_replaced().await;
    shown.until("before").await;

    let first = &shown.pictures[0].0;
    assert!(first.whole && first.fresh, "{first:?}");
    assert_eq!(rows_in(first), usize::from(SIZE.rows));
    worker.finish().await;
}

#[tokio::test]
async fn after_a_flood_the_hub_is_sent_where_it_ended() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;

    worker.type_in("t", "awk 'BEGIN{for(i=1;i<=200000;i++)print i}'; echo do''ne");

    until_screen_has(&mut shown, "done").await;
    let screen = screen(&shown.pictures);
    let done = screen.iter().position(|row| row == "done").unwrap();
    assert_eq!(screen[done - 1], "200000");
    worker.finish().await;
}

/// Small writes, each changing a row, so only the pace holds the pictures back.
#[tokio::test]
async fn pictures_come_at_most_about_60_a_second() {
    let worker = Worker::new();
    let started = Instant::now();
    let mut shown = worker.open("t").await;

    let counts = "awk 'BEGIN{for(i=1;i<=3000;i++){printf \"%d\\r\", i; fflush(); for(j=0;j<20000;j++);}}'";
    worker.type_in("t", &format!("{counts}; echo do''ne"));
    until_screen_has(&mut shown, "done").await;

    let elapsed = started.elapsed();
    let pictures = shown.pictures.iter().filter(|(picture, _)| picture.whole).count();
    let most = usize::try_from(elapsed.as_millis() / 16).unwrap() + 2;
    assert!((2..=most).contains(&pictures), "{pictures} pictures in {elapsed:?}");
    worker.finish().await;
}

/// Waits until a row of the screen is `text`, by its pictures rather than the output, which a wait searches again for
/// each frame that comes, and looks only when a picture has come.
async fn until_screen_has(shown: &mut Shown, text: &str) {
    let mut looked = 0;
    shown
        .until_pictures(|pictures| {
            let new = pictures.len() > looked;
            looked = pictures.len();
            new && screen(pictures).iter().any(|row| row == text)
        })
        .await;
}
