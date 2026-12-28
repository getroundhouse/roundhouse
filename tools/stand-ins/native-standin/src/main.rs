//! A scripted app-server used by adapter tests on every platform.
#![expect(clippy::unwrap_used, reason = "a test program whose failure must fail its caller")]

use std::collections::HashMap;
use std::io::{BufRead, Write as _};
use std::path::Path;

use serde_json::{Value, json};

/// Each comes before the name of a file in the working folder.
const HOLD_WHILE: &str = "hold-while ";
const OUTLIVED_WHILE: &str = "outlived-while ";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if as_a_descendant(&args) {
        return;
    }
    let file_login = std::env::var("AGY_CLI_FORCE_FILE_TOKEN_STORAGE").as_deref() == Ok("1");
    if args == ["login", "--status"] {
        if let Some(status) = given(if file_login { "native-file-login.txt" } else { "native-login.txt" }) {
            if status.starts_with("Error:") {
                eprintln!("{status}");
                std::process::exit(1);
            }
            println!("{status}");
            return;
        }
        eprintln!("Unknown option --status");
        std::process::exit(1);
    }
    if args == ["usage", "--json"] {
        let mut asks = std::fs::OpenOptions::new().create(true).append(true).open("native-usage-asks").unwrap();
        writeln!(asks, "{}", if file_login { "file" } else { "default" }).unwrap();
        hold_while_there("native-usage-held");
        if let Some(usage) = given("native-usage.json") {
            println!("{usage}");
            return;
        }
        eprintln!("error: usage is not available");
        std::process::exit(2);
    }
    if args.first().map(String::as_str) == Some("models") {
        run_models();
    }
    let (script_bytes, root): (Vec<u8>, std::path::PathBuf) = if let Ok(bytes) = std::fs::read("native-script.json") {
        (bytes, Path::new(".").to_path_buf())
    } else if let Ok(bytes) = std::fs::read("../native-script.json") {
        (bytes, Path::new("..").to_path_buf())
    } else if let Some(dir) = std::env::var_os("NATIVE_STANDIN_DIR").map(std::path::PathBuf::from) {
        (std::fs::read(dir.join("native-script.json")).unwrap(), dir)
    } else {
        panic!("native-script.json not found in CWD, parent, or NATIVE_STANDIN_DIR");
    };
    let root = root.as_path();
    let mut calls = prior_calls(root);
    record_line(root, &json!({ "launch_args": args, "file_login": file_login }));
    let rules: Vec<Value> = serde_json::from_slice(&script_bytes).unwrap();
    let mut input = std::io::stdin().lock();
    while let Some(line) = BufRead::lines(&mut input).next() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        record_line(root, &request);
        say(&json!({"method":"test/request","params":request}));
        let method = request["method"].as_str().unwrap_or_default();
        let count = calls.entry(method.to_owned()).or_default();
        *count += 1;
        if let Some(rule) = rules.iter().find(|rule| matches(rule, method, *count, &request["params"])) {
            for action in rule["actions"].as_array().unwrap() {
                act(action, &request, &mut input);
            }
        } else {
            default_reply(method, &request);
        }
    }
}

/// Whether this process is one that the stand-in started, once that has done all it does.
fn as_a_descendant(args: &[String]) -> bool {
    if args.iter().any(|arg| arg == "--descendant") {
        hold();
    }
    let Some(name) = args.iter().find_map(|arg| arg.strip_prefix(OUTLIVED_WHILE)) else { return false };
    hold_while_there(name);
    true
}

/// What a test left for a one-off call to print, in the working folder or, for a call made from a folder the test
/// doesn't choose, in `NATIVE_STANDIN_DIR`.
fn given(name: &str) -> Option<String> {
    let elsewhere = || {
        std::fs::read_to_string(std::env::var_os("NATIVE_STANDIN_DIR").map(std::path::PathBuf::from)?.join(name)).ok()
    };
    std::fs::read_to_string(name).ok().or_else(elsewhere)
}

fn default_reply(method: &str, request: &Value) {
    match method {
        "initialize"
        | "thread/settings/update"
        | "session/close"
        | "session/set_mode"
        | "session/set_config_option" => {
            say(&json!({"id":request["id"],"result":{}}));
        }
        "account/read" => {
            say(&json!({
                "id": request["id"],
                "result": {
                    "account": {"type": "chatgpt", "email": "dev@example.com", "planType": "pro"},
                    "requiresOpenaiAuth": true,
                }
            }));
        }
        "thread/start" => {
            say(&json!({"id":request["id"],"result":{"thread":{"id":"thread"},"model":"gpt-6-luna"}}));
        }
        "session/new" | "session/resume" => {
            let session_id = request["params"]["sessionId"].as_str().unwrap_or("session-1");
            say(&json!({
                "id": request["id"],
                "result": {
                    "sessionId": session_id,
                    "configOptions": [{
                        "id": "thought_level",
                        "currentValue": "medium",
                        "options": [
                            {"value": "low", "name": "Low"},
                            {"value": "medium", "name": "Medium"},
                            {"value": "high", "name": "High"},
                            {"value": "xhigh", "name": "Extra High"}
                        ]
                    }]
                }
            }));
        }
        _ => {}
    }
}

fn matches(rule: &Value, method: &str, count: u64, params: &Value) -> bool {
    rule["on"] == method
        && rule["at"].as_u64().is_none_or(|at| at == count)
        && rule.get("params").is_none_or(|expected| expected == params)
}

fn prior_calls(root: &Path) -> HashMap<String, u64> {
    let mut counts = HashMap::new();
    let Ok(existing) = std::fs::read_to_string(root.join("native-requests.jsonl")) else { return counts };
    for line in existing.lines() {
        if let Ok(value) = serde_json::from_str::<Value>(line)
            && let Some(method) = value["method"].as_str()
        {
            *counts.entry(method.to_owned()).or_default() += 1;
        }
    }
    counts
}

fn run_models() -> ! {
    let (bytes, root) = if let Ok(bytes) = std::fs::read("native-models.json") {
        (bytes, Path::new("."))
    } else {
        (std::fs::read("../native-models.json").unwrap(), Path::new(".."))
    };
    let spec: Value = serde_json::from_slice(&bytes).unwrap();
    if spec["descendant"].as_bool() == Some(true) {
        #[expect(
            clippy::zombie_processes,
            reason = "the test kills this process and its deliberately live descendant together"
        )]
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--descendant")
            .stdin(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::fs::write(root.join("descendant"), child.id().to_string()).unwrap();
    }
    if spec["hold"].as_bool() == Some(true) {
        std::fs::write(root.join("models-ready"), "ready").unwrap();
        hold();
    }
    if let Some(stdout) = spec["stdout"].as_str() {
        print!("{stdout}");
        std::io::stdout().flush().unwrap();
    }
    if let Some(stderr) = spec["stderr"].as_str() {
        eprint!("{stderr}");
        std::io::stderr().flush().unwrap();
    }
    std::process::exit(i32::try_from(spec["exit"].as_i64().unwrap_or(0)).unwrap());
}

/// In one write, since two that share a folder can record at once.
fn record_line(root: &Path, value: &Value) {
    let mut file =
        std::fs::OpenOptions::new().create(true).append(true).open(root.join("native-requests.jsonl")).unwrap();
    file.write_all(format!("{value}\n").as_bytes()).unwrap();
}

fn act(action: &Value, request: &Value, input: &mut impl BufRead) {
    match action.as_str() {
        Some("descendant") => {
            #[expect(
                clippy::zombie_processes,
                reason = "the test kills this process and its deliberately live descendant together"
            )]
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--descendant")
                .stdin(std::process::Stdio::null())
                .spawn()
                .unwrap();
            std::fs::write("descendant", child.id().to_string()).unwrap();
        }
        Some("account-ready") => std::fs::write("account-ready", "ready").unwrap(),
        // Takes only the start of the next message, so a test knows that it's being sent.
        Some("begin-next") => {
            assert!(!input.fill_buf().unwrap().is_empty(), "no other message was sent");
            std::fs::write("next-begun", "").unwrap();
        }
        Some("close-input") => {
            close_input();
            say(&json!({"method":"test/ready","params":{}}));
            hold();
        }
        // As a CLI that crashes, whatever it had still to say.
        Some("exit") => std::process::exit(1),
        Some("flood") => flood(),
        // So a test can look at what comes of the actions before this one, then take the file away.
        Some(action) if action.starts_with(HOLD_WHILE) => hold_while_there(&action[HOLD_WHILE.len()..]),
        #[cfg(unix)]
        Some(action) if action.starts_with(OUTLIVED_WHILE) => outlive(action),
        Some(other) => panic!("unknown script action {other}"),
        None => {
            let mut output = action.clone();
            if output.get("method").is_none() && output.get("id").is_none() {
                output["id"] = request["id"].clone();
            }
            say(&output);
        }
    }
}

/// As a command that left its CLI's process group and holds the CLI's output open, whatever happens to the CLI.
#[cfg(unix)]
fn outlive(action: &str) {
    use std::os::unix::process::CommandExt as _;
    #[expect(clippy::zombie_processes, reason = "it's there to outlive this process, and ends once its file has gone")]
    let _outlives = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(action)
        .stdin(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
}

/// As a CLI that never pauses for breath, in the first turn of a scripted thread.
fn flood() -> ! {
    let mut n = 0_u64;
    loop {
        let message = json!({"type":"agentMessage","id":format!("flood-{n}"),"text":n.to_string()});
        say(&json!({"method":"item/completed","params":{"threadId":"thread","turnId":"one","item":message}}));
        n += 1;
    }
}

fn say(value: &Value) {
    println!("{value}");
    std::io::stdout().flush().unwrap();
}

/// A test that looks at a call while it runs keeps it here until it takes the file away.
#[expect(clippy::disallowed_methods, reason = "the stand-in's pace between looks for the file")]
fn hold_while_there(name: &str) {
    while Path::new(name).exists() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn hold() -> ! {
    loop {
        std::thread::park();
    }
}

#[cfg(unix)]
fn close_input() {
    use std::os::fd::{AsRawFd as _, FromRawFd as _};
    // SAFETY: this test process never accesses stdin again: the caller parks until it is killed.
    drop(unsafe { std::fs::File::from_raw_fd(std::io::stdin().as_raw_fd()) });
}

#[cfg(windows)]
fn close_input() {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
    // SAFETY: this test process never accesses stdin again: the caller parks until it is killed.
    drop(unsafe { std::fs::File::from_raw_handle(std::io::stdin().as_raw_handle()) });
}
