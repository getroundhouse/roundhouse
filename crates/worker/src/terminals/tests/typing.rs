use protocol::terminal::{Key, KeyPress, Mods, Typed};

use super::harness::Worker;

fn key(key: Key) -> Typed {
    Typed::Key(KeyPress { key, mods: Mods::default(), text: None, consumed: Mods::default() })
}

/// A program that reads `count` bytes as they're typed and writes each in hex, once it has set what `modes` set, and
/// said so, and says once the terminal is back as the shell reads lines, for what's typed next.
fn reading(modes: &str, count: usize) -> String {
    // The quotes keep the shell's echo of the line from reading as its having said so.
    format!(
        "stty raw -echo; printf '{modes}rea''dy'; head -c {count} | od -An -tx1 | tr -s ' '; stty sane; echo do''ne"
    )
}

/// The mode set just before is known only to the worker's copy of the terminal.
#[tokio::test]
async fn a_key_is_read_by_the_mode_the_program_set_just_before() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;

    worker.type_in("t", &reading(r"\033[?1h", 3));
    shown.until("ready").await;
    worker.typed("t", key(Key::Up)).unwrap();

    shown.until("1b 4f 41").await;
    worker.finish().await;
}

/// Each client scrolls its own history. What's pasted, and text as it is, reach the program as they are.
#[tokio::test]
async fn the_wheel_is_read_as_arrows_only_on_a_programs_screen_that_asked() {
    let worker = Worker::new();
    let mut shown = worker.open("t").await;

    worker.type_in("t", &reading("", 2));
    shown.until("ready").await;
    worker.typed("t", Typed::Wheel { lines: -3 }).unwrap();
    worker.typed("t", Typed::Text { text: "é".into() }).unwrap();
    shown.until("c3 a9").await;
    shown.until("done").await;

    worker.type_in("t", &reading(r"\033[?1049h\033[?1007h", 7));
    shown.until("ready").await;
    worker.typed("t", Typed::Wheel { lines: 2 }).unwrap();
    worker.typed("t", Typed::Paste { text: "x".into() }).unwrap();
    shown.until("1b 5b 42 1b 5b 42 78").await;
    worker.finish().await;
}
