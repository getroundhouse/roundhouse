//! Opens TextEdit on a separate display, types into a document there and reads the text back, with what the person
//! has in front left there. It needs Accessibility and Screen Recording for the program that runs it, and shows a
//! display on the person's screen while it runs, so it's run by hand:
//! `cargo test -p computer --test textedit -- --ignored`.

#![cfg(target_os = "macos")]

use std::process::Command;

use computer::{Driver, Frame};

const TYPED: &str = "Typed on a separate display";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "makes a display and types into TextEdit there, which needs Accessibility and Screen Recording"]
async fn textedit_types_on_a_separate_display() {
    let driver = Driver::start().unwrap();
    let display = driver.make_display("Roundhouse's test", 1280, 800).await.unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("typed.txt");
    std::fs::write(&file, "").unwrap();

    // Each TextEdit running, so the test ends only the one it opened.
    let listed = Command::new("pgrep").args(["-x", "TextEdit"]).output().unwrap();
    let open_before: Vec<u32> =
        String::from_utf8_lossy(&listed.stdout).lines().map(|pid| pid.parse().unwrap()).collect();
    let window = driver.open("TextEdit", &file).await.unwrap();
    assert!(!open_before.contains(&window.pid), "the driver gave the TextEdit that was open already");
    let _quits = Quits(window.pid);
    let half = Frame { width: display.width / 2.0, height: display.height / 2.0, ..display };
    driver.move_window(window, half).await.unwrap();
    driver.type_text(window, TYPED).await.unwrap();

    let values = driver.values(window).await.unwrap();
    assert!(values.iter().any(|value| value.contains(TYPED)), "TextEdit's window holds {values:?}");
    let frame = driver.frame(window).await.unwrap();
    let on_display = frame.x >= display.x
        && frame.y >= display.y
        && frame.x + frame.width <= display.x + display.width
        && frame.y + frame.height <= display.y + display.height;
    assert!(on_display, "TextEdit's window is at {frame:?}, off the display at {display:?}");
}

/// Ends the TextEdit this test opened, which has a document it hasn't saved, so it would otherwise ask.
struct Quits(u32);

impl Drop for Quits {
    fn drop(&mut self) {
        let _ = Command::new("kill").args(["-9", &self.0.to_string()]).status();
    }
}
