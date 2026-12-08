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

#[tokio::test(flavor = "multi_thread")]
async fn runtime_enable_is_never_sent() {
    let (client, _events, mut browser) = connected();

    let refused = client.send("Runtime.enable", json!({}), None, LIMIT).await;
    let next = sent(&client, "Runtime.evaluate", None);
    let command = browser.command();
    browser.reply(&json!({ "id": command["id"], "result": {} }));

    assert!(matches!(refused, Err(CommandError::NeverSent { method: "Runtime.enable" })), "{refused:?}");
    assert_eq!(command["method"], "Runtime.evaluate", "the first command the browser read");
    next.await.unwrap().unwrap();
}
