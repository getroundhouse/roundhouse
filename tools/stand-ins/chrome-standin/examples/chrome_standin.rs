//! Stands in for Chrome on its debugging pipe. It reads commands from the pipe as Chrome does, on descriptors 3 and 4,
//! or the handles `--remote-debugging-io-pipes` names, each ended by a NUL. It answers `Browser.getVersion` with a
//! headless user agent, or the one `--user-agent` gives, and `Browser.close` by exiting, and refuses every other
//! command. It writes a line of JSON to `standin-record.jsonl` beside itself for its arguments as it starts, and for
//! each command.
#![expect(clippy::unwrap_used, reason = "a test program whose failure must fail its caller")]

use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};

use serde_json::{Value, json};

const VERSION: &str = "158.0.8127.107";
const HEADLESS: &str =
    "Mozilla/5.0 (Stand-in) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    record(&json!({ "args": args }));
    let given = |switch: &str| args.iter().find_map(|arg| arg.strip_prefix(switch)).map(str::to_string);
    let (reads, writes) = match given("--remote-debugging-io-pipes=") {
        Some(pipes) => {
            let (reads, writes) = pipes.split_once(',').unwrap();
            (reads.parse().unwrap(), writes.parse().unwrap())
        }
        None => (3, 4),
    };
    let user_agent = given("--user-agent=").unwrap_or_else(|| HEADLESS.to_string());
    let (commands, mut replies) = (BufReader::new(pipe(reads)), pipe(writes));
    for command in commands.split(0) {
        let command: Value = serde_json::from_slice(&command.unwrap()).unwrap();
        record(&json!({ "method": command["method"], "session": command["sessionId"] }));
        let reply = match command["method"].as_str().unwrap_or_default() {
            "Browser.getVersion" => json!({ "result": {
                "protocolVersion": "1.3",
                "product": format!("Chrome/{VERSION}"),
                "userAgent": user_agent,
            } }),
            "Browser.close" => json!({ "result": {} }),
            method => json!({ "error": { "code": -32601, "message": format!("'{method}' wasn't found") } }),
        };
        let mut reply = reply.as_object().unwrap().clone();
        reply.insert("id".to_string(), command["id"].clone());
        if let Some(session) = command.get("sessionId") {
            reply.insert("sessionId".to_string(), session.clone());
        }
        replies.write_all(&serde_json::to_vec(&reply).unwrap()).unwrap();
        replies.write_all(b"\0").unwrap();
        if command["method"] == "Browser.close" {
            return;
        }
    }
}

fn record(line: &Value) {
    let path = std::env::current_exe().unwrap().with_file_name("standin-record.jsonl");
    let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(file, "{line}").unwrap();
}

#[cfg(unix)]
fn pipe(number: u32) -> File {
    use std::os::fd::FromRawFd as _;
    // SAFETY: the program that started this one put its pipe there, and nothing else here owns it.
    unsafe { File::from_raw_fd(i32::try_from(number).unwrap()) }
}

#[cfg(windows)]
fn pipe(number: u32) -> File {
    use std::os::windows::io::FromRawHandle as _;
    let handle = std::ptr::with_exposed_provenance_mut(usize::try_from(number).unwrap());
    // SAFETY: the program that started this one gave it this handle to its pipe, and nothing else here owns it.
    unsafe { File::from_raw_handle(handle) }
}
