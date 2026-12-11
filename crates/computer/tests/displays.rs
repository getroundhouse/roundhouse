//! Two processes each make a display while the other holds one, as two chats' helpers do. It shows two displays on the
//! person's screen while it runs, so it's run by hand: `cargo test -p computer --test displays -- --ignored`.

#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

use computer::Driver;

const HOLDER: &str = "holds_a_display_until_its_input_closes";
/// Set for the processes the test starts, so the holder does nothing when it's run with the other ignored tests.
const HOLDS: &str = "COMPUTER_TEST_HOLDS_A_DISPLAY";

#[test]
#[ignore = "makes two displays on the person's screen"]
fn two_processes_each_make_a_display() {
    let mut holders: Vec<_> = (0..2)
        .map(|_| {
            Command::new(std::env::current_exe().unwrap())
                .args([HOLDER, "--exact", "--ignored", "--nocapture"])
                .env(HOLDS, "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    // Each says what came of its display and holds it until its input closes, so the second makes one while the
    // first still holds one.
    let said: Vec<String> = (holders.iter_mut())
        .map(|holder| {
            let mut lines = BufReader::new(holder.stdout.as_mut().unwrap()).lines().map(Result::unwrap);
            lines.find(|line| line.starts_with("made ") || line.starts_with("failed ")).unwrap()
        })
        .collect();
    for mut holder in holders {
        drop(holder.stdin.take());
        holder.wait().unwrap();
    }
    assert!(said.iter().all(|line| line.starts_with("made ")), "{said:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "run by two_processes_each_make_a_display, each time in a separate process"]
async fn holds_a_display_until_its_input_closes() {
    if std::env::var_os(HOLDS).is_none() {
        return;
    }
    let driver = Driver::start().unwrap();
    match driver.make_display("Roundhouse's test", 800, 640).await {
        Ok(frame) => println!("made {frame:?}"),
        Err(error) => println!("failed {error}"),
    }
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}
