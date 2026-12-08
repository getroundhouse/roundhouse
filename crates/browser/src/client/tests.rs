use std::io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::*;

const LIMIT: Duration = Duration::from_secs(10);

/// The browser's ends of the pipe, played by the test.
struct Browser {
    reads: BufReader<PipeReader>,
    writes: PipeWriter,
}

impl Browser {
    fn command(&mut self) -> Value {
        let mut command = Vec::new();
        self.reads.read_until(0, &mut command).unwrap();
        assert_eq!(command.pop(), Some(0), "each command ends in a NUL");
        serde_json::from_slice(&command).unwrap()
    }

    fn say(&mut self, bytes: &[u8]) {
        self.writes.write_all(bytes).unwrap();
    }

    fn reply(&mut self, message: &Value) {
        self.say(format!("{message}\0").as_bytes());
    }
}

fn connected() -> (Arc<Client>, Events, Browser) {
    let (browser_reads, to_browser) = std::io::pipe().unwrap();
    let (from_browser, browser_writes) = std::io::pipe().unwrap();
    let (client, events) = Client::over(from_browser, to_browser);
    (Arc::new(client), events, Browser { reads: BufReader::new(browser_reads), writes: browser_writes })
}

fn sent(
    client: &Arc<Client>,
    method: &'static str,
    session: Option<SessionId>,
) -> JoinHandle<Result<Value, CommandError>> {
    sent_within(client, method, session, LIMIT)
}

fn sent_within(
    client: &Arc<Client>,
    method: &'static str,
    session: Option<SessionId>,
    limit: Duration,
) -> JoinHandle<Result<Value, CommandError>> {
    let client = Arc::clone(client);
    tokio::spawn(async move { client.send(method, json!({ "asked": method }), session.as_ref(), limit).await })
}

#[tokio::test(flavor = "multi_thread")]
async fn each_reply_goes_to_the_command_with_its_id_whatever_the_order() {
    let (client, _events, mut browser) = connected();

    let first = sent(&client, "Browser.getVersion", None);
    let one = browser.command();
    let second = sent(&client, "Page.navigate", Some(SessionId("A1B2".to_string())));
    let two = browser.command();
    browser.reply(&json!({ "id": two["id"], "result": { "said": "second" }, "sessionId": "A1B2" }));
    browser.reply(&json!({ "id": one["id"], "result": { "said": "first" } }));

    let asked = json!({ "id": one["id"], "method": "Browser.getVersion", "params": { "asked": "Browser.getVersion" } });
    assert_eq!(one, asked, "with no sessionId for a command to the browser itself");
    assert_eq!(two["sessionId"], "A1B2");
    assert_ne!(one["id"], two["id"]);
    assert_eq!(first.await.unwrap().unwrap(), json!({ "said": "first" }));
    assert_eq!(second.await.unwrap().unwrap(), json!({ "said": "second" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_read_however_the_pipe_splits_them() {
    let (_client, mut events, mut browser) = connected();
    let split = r#"{"method":"Page.frameNavigated","params":{"title":"Grüße"},"sessionId":"S1"}"#.as_bytes();
    let middle_of_the_u = split.iter().position(|byte| *byte == 0xC3).unwrap() + 1;

    browser.say(&split[..middle_of_the_u]);
    browser.say(&split[middle_of_the_u..]);
    browser.say(b"\0{\"method\":\"Target.targetCreated\",\"params\":{}}\0{\"method\":\"Target.targetDestroyed\"}\0");

    let mut said = Vec::new();
    for _ in 0..3 {
        said.push(events.recv().await.unwrap());
    }
    assert_eq!(said[0].params["title"], "Grüße");
    assert_eq!(said[0].session, Some(SessionId("S1".to_string())));
    let methods: Vec<_> = said.iter().map(|event| event.method.as_str()).collect();
    assert_eq!(methods, ["Page.frameNavigated", "Target.targetCreated", "Target.targetDestroyed"]);
    assert_eq!((&said[1].session, &said[2].params), (&None, &Value::Null));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_says_the_browsers_code_and_message() {
    let (client, _events, mut browser) = connected();

    let refused = sent(&client, "Page.navigate", None);
    let command = browser.command();
    browser.reply(&json!({ "id": command["id"], "error": { "code": -32000, "message": "Cannot navigate" } }));

    let refused = refused.await.unwrap();
    assert!(
        matches!(&refused, Err(CommandError::Refused { method, code: -32000, message }) if method == "Page.navigate" && message == "Cannot navigate"),
        "{refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_not_answered_in_time_fails_and_its_late_answer_is_dropped() {
    let (client, _events, mut browser) = connected();

    let late = sent_within(&client, "Page.navigate", None, Duration::from_millis(50)).await.unwrap();
    let unanswered = browser.command();
    browser.reply(&json!({ "id": unanswered["id"], "result": {} }));
    let next = sent(&client, "Browser.getVersion", None);
    let command = browser.command();
    browser.reply(&json!({ "id": command["id"], "result": { "product": "Chrome" } }));

    assert!(matches!(late, Err(CommandError::TimedOut { .. })), "{late:?}");
    assert_eq!(next.await.unwrap().unwrap(), json!({ "product": "Chrome" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn once_the_pipe_ends_what_waits_and_what_comes_after_fails_and_events_end() {
    let (client, mut events, mut browser) = connected();

    let waiting = sent(&client, "Page.navigate", None);
    browser.command();
    drop(browser);

    assert!(matches!(waiting.await.unwrap(), Err(CommandError::Closed)));
    assert!(events.recv().await.is_none());
    assert!(matches!(sent(&client, "Browser.getVersion", None).await.unwrap(), Err(CommandError::Closed)));
}

/// `Runtime.enable` a page can tell was sent, and the rest read or write files of the hub's machine.
#[tokio::test(flavor = "multi_thread")]
async fn commands_a_page_can_tell_or_that_reach_the_hubs_files_are_never_sent() {
    let (client, _events, mut browser) = connected();
    let never = [
        ("Runtime.enable", json!({})),
        ("DOM.setFileInputFiles", json!({ "files": ["/etc/hosts"], "backendNodeId": 1 })),
        ("Page.setInterceptFileChooserDialog", json!({ "enabled": true })),
        ("Network.loadNetworkResource", json!({ "url": "file:///etc/hosts" })),
        ("IO.read", json!({ "handle": "1" })),
        (
            "Input.dispatchDragEvent",
            json!({ "type": "drop", "x": 1, "y": 1, "data": { "items": [], "files": ["/etc/hosts"], "dragOperationsMask": 1 } }),
        ),
        ("Browser.setDownloadBehavior", json!({ "behavior": "allow", "downloadPath": "/tmp" })),
        ("Browser.setDownloadBehavior", json!({ "behavior": "default" })),
        ("Page.setDownloadBehavior", json!({ "behavior": "allow", "downloadPath": "/tmp" })),
    ];

    let mut refused = Vec::new();
    for (method, params) in never {
        refused.push(client.send(method, params, None, LIMIT).await);
    }
    let sent: Vec<_> = [
        ("Browser.setDownloadBehavior", json!({ "behavior": "deny" })),
        (
            "Input.dispatchDragEvent",
            json!({ "type": "dragEnter", "x": 1, "y": 1, "data": { "items": [], "dragOperationsMask": 1 } }),
        ),
        ("Runtime.evaluate", json!({ "expression": "1" })),
    ]
    .into_iter()
    .map(|(method, params)| {
        let client = Arc::clone(&client);
        tokio::spawn(async move { client.send(method, params, None, LIMIT).await })
    })
    .collect();
    let mut read = Vec::new();
    for _ in 0..sent.len() {
        let command = browser.command();
        browser.reply(&json!({ "id": command["id"], "result": {} }));
        read.push(command["method"].clone());
    }

    for refused in refused {
        assert!(matches!(refused, Err(CommandError::NeverSent { .. })), "{refused:?}");
    }
    read.sort_by_key(ToString::to_string);
    assert_eq!(
        read,
        ["Browser.setDownloadBehavior", "Input.dispatchDragEvent", "Runtime.evaluate"],
        "only these were read"
    );
    for sending in sent {
        sending.await.unwrap().unwrap();
    }
}
