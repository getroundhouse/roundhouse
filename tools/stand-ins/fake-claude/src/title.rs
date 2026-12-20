//! The one-off call that titles a prompt. It fails with no title, so a test that isn't about titles keeps the prompt's
//! first line. `titled:` is for tests that share a `$FAKE_CLAUDE_STATE`, where a `title` file would title every test's
//! prompts. While `title-held` exists it waits, running a child process as a hook would.

use std::io::BufRead as _;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};

#[expect(clippy::disallowed_methods, reason = "the pace a held title call looks again whether the test has let it go")]
pub(crate) fn answer(state: Option<&Path>) {
    let Some(message) = prompt_line(state) else {
        return;
    };
    let state = state.expect("FAKE_CLAUDE_STATE");
    let prompt = crate::prompt::read_prompt(&message["message"]["content"]);
    std::fs::write(state.join("title-prompt"), &prompt).unwrap();
    std::fs::write(state.join("title-images"), crate::prompt::attached()).unwrap();
    std::fs::write(state.join("title-token"), std::env::var("CLAUDE_CODE_OAUTH_TOKEN").unwrap_or_default()).unwrap();
    if state.join("title-held").exists() {
        let mut started = Command::new("sleep").arg("300").spawn().unwrap();
        // Renamed into place, since a test that saw the file before it was written would stop the call too soon.
        let pending = state.join(format!("title-pids-{}", std::process::id()));
        std::fs::write(&pending, format!("{} {}", std::process::id(), started.id())).unwrap();
        std::fs::rename(pending, state.join("title-pids")).unwrap();
        while state.join("title-held").exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        started.kill().unwrap();
        started.wait().unwrap();
    }
    let carried = prompt.split_once("titled:").and_then(|(_, title)| title.lines().next()).map(str::to_string);
    let Some(title) = carried.or_else(|| std::fs::read_to_string(state.join("title")).ok()) else {
        eprintln!("Error: no title to give");
        std::process::exit(1);
    };
    let session_id = "00000000-0000-0000-0000-000000000000";
    println!("{}", json!({"type": "system", "subtype": "init", "session_id": session_id}));
    let result = json!({
        "type": "result", "subtype": "success", "is_error": false, "result": title, "num_turns": 1,
        "session_id": session_id,
    });
    println!("{result}");
    println!("{}", json!({"type": "system", "subtype": "session_state_changed", "state": "idle"}));
}

fn prompt_line(state: Option<&Path>) -> Option<Value> {
    let out = std::sync::Arc::new(parking_lot::Mutex::new(std::io::stdout()));
    for line in std::io::stdin().lock().lines() {
        let value: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if value["type"] == "user" {
            return Some(value);
        }
        let reply = match value["request"]["subtype"].as_str() {
            Some("apply_flag_settings") => {
                crate::settings::apply_flag_settings(&value["request"]["settings"]);
                Value::Null
            }
            Some("initialize") => crate::settings::initialize_reply(state),
            Some("get_settings") => json!({"effective":crate::settings::effective()}),
            other => panic!("unexpected title control {other:?}"),
        };
        crate::answer_control(&out, &value["request_id"], Ok(reply));
    }
    None
}
