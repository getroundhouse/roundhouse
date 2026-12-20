//! The `computer` server, which passes each call to the chat's helper as an action, and its answer to the agent as the
//! tool's result, here through `computer-helper-standin`, the helper with pretend apps.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::RunId;
use protocol::worker::{AskAnswer, AskReply, ComputerAllowed, UseComputer, WorkerAsk, WorkerFrame};
use serde_json::{Value, json};

use super::support::{answered_with, caller_in, code, headers, request};
use super::*;
use crate::tools::{Caller, Computers, Lease, Tools};

/// As long as a helper takes to exit once its input closes, with room for a busy machine.
const ENDING: Duration = Duration::from_secs(10);

/// What the stand-in hub does with each ask to use the computer.
#[derive(Clone, Copy)]
enum Hub {
    Allows,
    /// As while computer use is off.
    Refuses,
    /// As while it restarts.
    AnswersNothing,
}

/// Tools whose chat `s` has an agent running for as long as the lease is held, with its helpers' records in `records`,
/// and whose hub allows each call.
fn tools(records: &Path) -> (Tools, Arc<Caller>, Lease) {
    tools_with(records, Arc::new(Mutex::new(Hub::Allows)))
}

/// As [`tools`], but the hub does what `hub` says when it's asked.
fn tools_with(records: &Path, hub: Arc<Mutex<Hub>>) -> (Tools, Arc<Caller>, Lease) {
    let (frames, mut sent) = tokio::sync::mpsc::channel(8);
    let asks = Arc::new(Asks::new(frames));
    let answering = asks.clone();
    tokio::spawn(async move {
        while let Some(queued) = sent.recv().await {
            let frame = queued.frame;
            let WorkerFrame::Ask { id, ask: WorkerAsk::Computer(UseComputer {}), .. } = frame else { continue };
            let reply = match *hub.lock() {
                Hub::Allows => Ok(AskReply::Computer(ComputerAllowed {})),
                Hub::Refuses => Err(ApiError::new(ErrorCode::Unavailable, "Computer use is off")),
                Hub::AnswersNothing => continue,
            };
            answering.answer(AskAnswer { answer: id, outcome: reply.into() });
        }
    });
    let mut tools = Tools::for_a_test(asks);
    tools.computers = Arc::new(Computers::stand_in(records.to_path_buf()));
    let caller = Arc::new(caller_in(records));
    let lease = tools.computers.lease(caller.clone(), RunId::new(1));
    lease.started(Arc::new(agents::testing::Process::default()));
    (tools, caller, lease)
}

/// The numbers the chat's helpers were started with, one for each still running.
fn helpers(records: &Path) -> Vec<String> {
    let names = std::fs::read_dir(records).unwrap().map(|entry| entry.unwrap().file_name());
    let mut numbers: Vec<_> = names.map(|name| name.to_string_lossy().rsplit('-').next().unwrap().to_owned()).collect();
    numbers.sort();
    numbers
}

async fn at_computer(tools: &Tools, caller: &Caller, headers: &Headers, body: &[u8]) -> Answer {
    answered_with(Served::Computer, tools, caller, headers, body).await
}

async fn called(tools: &Tools, caller: &Caller, tool: &str, arguments: Value) -> Value {
    let call = json!({ "name": tool, "arguments": arguments });
    at_computer(tools, caller, &headers("tools/call", Some(tool)), &request("tools/call", &call)).await.to_json()
}

/// The text the helper answered with.
fn text_of(result: &Value) -> &str {
    result["result"]["content"][0]["text"].as_str().unwrap()
}

/// A file named from the workspace's folder is opened from the caller's, which the pretend app's text area shows.
#[tokio::test]
async fn each_call_is_the_chats_helpers_action_and_its_answer_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let (tools, caller, _lease) = tools(dir.path());
    let worktree = dir.path();

    let opened = called(&tools, &caller, "open_app", json!({ "app": "TextEdit", "files": ["notes.txt"] })).await;
    let read = called(&tools, &caller, "read_window", json!({ "window": 1 })).await;

    assert!(text_of(&opened).starts_with("Opened TextEdit, with these windows:\n- window 1: \"notes.txt\""));
    let file = worktree.join("notes.txt").display().to_string();
    assert!(text_of(&read).contains(&format!("[1] AXTextArea = {file:?}")), "{read}");
    for result in [&opened, &read] {
        assert_eq!(result["result"]["isError"], false);
        assert_eq!(result["result"]["content"].as_array().unwrap().len(), 1, "the step's sentence isn't sent yet");
    }
}

#[tokio::test]
async fn a_screenshot_is_given_as_an_image_after_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let (tools, caller, _lease) = tools(dir.path());

    called(&tools, &caller, "open_app", json!({ "app": "TextEdit" })).await;
    let shot = called(&tools, &caller, "take_screenshot", json!({ "window": 1 })).await;

    let content = &shot["result"]["content"];
    assert!(text_of(&shot).starts_with("Untitled in TextEdit, 800 by 600 pixels."), "{shot}");
    assert_eq!(content[1], json!({ "type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png" }));
}

/// What the helper couldn't be asked, or what a chat with no agent running asks, is the agent's to read as the result,
/// not MCP failing. A tool this server doesn't have is refused as MCP refuses a call.
#[tokio::test]
async fn what_cant_be_asked_says_why_and_a_tool_it_doesnt_have_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (tools, caller, lease) = tools(dir.path());

    let no_window = called(&tools, &caller, "read_window", json!({})).await;
    let nowhere = called(&tools, &caller, "click", json!({ "window": 7 })).await;
    let from_home = called(&tools, &caller, "open_app", json!({ "app": "TextEdit", "files": ["~/a.txt"] })).await;
    let empty = called(&tools, &caller, "open_app", json!({ "app": "TextEdit", "files": [""] })).await;
    let unknown = at_computer(
        &tools,
        &caller,
        &headers("tools/call", Some("navigate")),
        &request("tools/call", &json!({ "name": "navigate", "arguments": {} })),
    )
    .await;
    drop(lease);
    let ended = called(&tools, &caller, "read_window", json!({ "window": 7 })).await;

    let said = |result: &Value| (result["result"]["isError"].clone(), result["result"]["content"][0]["text"].clone());
    assert_eq!(said(&no_window), (json!(true), json!("Give `window`, a number `open_app` or `list_windows` gave.")));
    assert!(said(&nowhere).1.as_str().unwrap().contains("or `x` and `y`"));
    for not_a_file in [&from_home, &empty] {
        assert_eq!(said(not_a_file).0, json!(true));
        assert!(said(not_a_file).1.as_str().unwrap().contains("none from `~`"), "{not_a_file}");
    }
    assert_eq!(code(&unknown), Code::InvalidParams);
    assert_eq!(said(&ended).0, json!(true));
    assert!(said(&ended).1.as_str().unwrap().contains("isn't running"));
}

/// Turning computer use off ends the chat's helper at its next call, so the apps it opened come back to the person's
/// screen, and turned on again, the call after starts another.
#[tokio::test]
async fn a_call_the_hub_doesnt_allow_says_why_and_ends_the_chats_helper() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(Mutex::new(Hub::Allows));
    let (tools, caller, _lease) = tools_with(dir.path(), hub.clone());
    let open = || called(&tools, &caller, "open_app", json!({ "app": "TextEdit" }));

    let first = open().await;
    let while_on = helpers(dir.path());
    *hub.lock() = Hub::Refuses;
    let refused = open().await;
    waiting::task::until(ENDING, "the chat's helper ended", || helpers(dir.path()).is_empty()).await;
    *hub.lock() = Hub::Allows;
    let again = open().await;

    assert_eq!((&first["result"]["isError"], &again["result"]["isError"]), (&json!(false), &json!(false)));
    assert_eq!(while_on, ["0.pid"]);
    assert_eq!(refused["result"]["isError"], true);
    assert_eq!(refused["result"]["content"][0]["text"], "Roundhouse's hub didn't allow it: Computer use is off");
    assert_eq!(helpers(dir.path()), ["1.pid"]);
}

/// A hub restarting, as for an update, doesn't answer for a time, which ends no chat's helper.
#[tokio::test]
async fn a_call_the_hub_doesnt_answer_does_nothing_and_leaves_the_chats_helper() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Arc::new(Mutex::new(Hub::Allows));
    let (tools, caller, _lease) = tools_with(dir.path(), hub.clone());
    let open = || called(&tools, &caller, "open_app", json!({ "app": "TextEdit" }));

    open().await;
    *hub.lock() = Hub::AnswersNothing;
    // So the hub isn't waited for in real time.
    tokio::time::pause();
    let unheard = open().await;
    tokio::time::resume();
    let listed = tools.computers.act(&caller, ::computer::Action::Windows { app: None }).await.unwrap().text;

    assert_eq!(unheard["result"]["isError"], true);
    assert_eq!(unheard["result"]["content"][0]["text"], "Nothing was done, since the hub didn't answer within 5s.");
    assert_eq!(listed.matches("- window").count(), 1, "only the first call opened an app: {listed}");
    assert_eq!(helpers(dir.path()), ["0.pid"], "the helper that was running answered");
}
