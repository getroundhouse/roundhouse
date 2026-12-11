//! Stands in for a chat's helper, a line of JSON each way on stdin and stdout. Given `refuses` and why, it says it
//! can't use apps, and exits. Given `silent`, it says nothing, as a helper whose driver never starts. Given `ready`, it
//! says it's ready, then answers each action with its tag as the summary and the line it was given as the text, but
//! for these, which let a test see what the worker does when a helper misbehaves:
//!
//! - **Opening an app called `exit`** exits without answering, as a helper that crashed would.
//! - **Typing `hang`** answers nothing from then on, as a helper held up by an app would, though it goes on reading.
//! - **Reading with `find` naming a folder** makes `asked` there, and answers once the test makes `answer` there.
#![expect(clippy::unwrap_used, reason = "a test program whose failure must fail its caller")]

use std::io::{BufRead as _, Write as _};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("refuses") => return say(&json!({ "started": "failed", "why": args.next().unwrap() })),
        Some("ready") => say(&json!({ "started": "ready" })),
        Some("silent") => return std::io::stdin().lock().lines().for_each(drop),
        other => panic!("a stand-in helper is given `ready`, `refuses` or `silent`, not {other:?}"),
    }
    let mut hung = false;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let action: Value = serde_json::from_str(&line).unwrap();
        let tag = action["action"].as_str().unwrap();
        match tag {
            _ if hung => continue,
            "open" if action["app"] == "exit" => std::process::exit(1),
            "type" if action["text"] == "hang" => {
                hung = true;
                continue;
            }
            "read" if action["find"].is_string() => {
                let folder = Path::new(action["find"].as_str().unwrap());
                std::fs::write(folder.join("asked"), "").unwrap();
                let answer = folder.join("answer");
                waiting::thread::until(Duration::from_secs(60), "the test said to answer", || answer.exists());
            }
            _ => {}
        }
        say(&json!({ "text": line, "summary": tag }));
    }
}

fn say(line: &Value) {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{line}").unwrap();
    stdout.flush().unwrap();
}
