use std::io::{BufRead as _, BufReader, PipeWriter, Write as _};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::client::{Client, SessionId};

/// How long the played browser waits for a command, so one that never comes fails the test rather than hanging it.
const SENT_WITHIN: Duration = Duration::from_secs(10);

/// The browser's ends of the pipe, played by the test.
struct Played {
    commands: Receiver<Value>,
    writes: PipeWriter,
}

impl Played {
    fn command(&mut self) -> Value {
        self.commands.recv_timeout(SENT_WITHIN).expect("the next command wasn't sent")
    }

    /// Reads the next command, which must be `method`, and answers it with `result`.
    fn answer(&mut self, method: &str, result: &Value) -> Value {
        let command = self.command();
        assert_eq!(command["method"], method, "{command}");
        self.say(&json!({ "id": command["id"], "result": result }));
        command
    }

    fn say(&mut self, message: &Value) {
        self.writes.write_all(format!("{message}\0").as_bytes()).unwrap();
    }

    fn attaches(&mut self, session: &str, target: &str, kind: &str, opener: Option<&str>) {
        let info = json!({ "targetId": target, "type": kind, "browserContextId": "C1", "openerId": opener });
        let params = json!({ "sessionId": session, "targetInfo": info, "waitingForDebugger": true });
        self.say(&json!({ "method": "Target.attachedToTarget", "params": params }));
    }
}

/// Following a browser played by the test, with one context open, `C1`. The client is held as the browser's owner
/// would hold it.
async fn following() -> (Contexts, Played, Arc<Client>) {
    let (browser_reads, to_browser) = std::io::pipe().unwrap();
    let (from_browser, browser_writes) = std::io::pipe().unwrap();
    let (client, events) = Client::over(from_browser, to_browser);
    let (sent, commands) = mpsc::channel();
    // A separate thread, since the pipe can only be read by blocking, which can't wait for a limit.
    std::thread::spawn(move || {
        for command in BufReader::new(browser_reads).split(0) {
            let Ok(command) = command else { return };
            if sent.send(serde_json::from_slice(&command).unwrap()).is_err() {
                return;
            }
        }
    });
    let mut played = Played { commands, writes: browser_writes };
    let client = Arc::new(client);
    let following =
        tokio::spawn(async move { Contexts::follow(&client, events).await.map(|contexts| (contexts, client)) });
    played.answer("Target.setAutoAttach", &json!({}));
    let (contexts, client) = following.await.unwrap().unwrap();
    let opening = tokio::spawn({
        let contexts = contexts.clone();
        async move { contexts.open().await }
    });
    played.answer("Target.createBrowserContext", &json!({ "browserContextId": "C1" }));
    let refused = played.answer("Browser.setDownloadBehavior", &json!({}));
    assert_eq!(refused["params"], json!({ "behavior": "deny", "browserContextId": "C1" }));
    assert_eq!(opening.await.unwrap().unwrap(), ContextId("C1".to_string()));
    (contexts, played, client)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_runs_once_followed_and_hears_only_its_own_events_until_it_closes() {
    let (contexts, mut played, _client) = following().await;
    let opening = tokio::spawn({
        let contexts = contexts.clone();
        async move { contexts.open_tab(&ContextId("C1".to_string())).await }
    });
    let asked = played.command();
    // As Chrome does, the tab is attached before the answer that made it.
    played.attaches("S1", "T1", "page", None);
    played.say(&json!({ "id": asked["id"], "result": { "targetId": "T1" } }));
    let resumed = played.answer("Runtime.runIfWaitingForDebugger", &json!({}));
    let tab = opening.await.unwrap().unwrap();
    let mut events = tab.events();

    played.say(&json!({ "method": "Page.loadEventFired", "params": { "of": "T1" }, "sessionId": "S1" }));
    played.say(&json!({ "method": "Page.loadEventFired", "params": { "of": "another" }, "sessionId": "S9" }));
    played.say(&json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "S1", "targetId": "T1" } }));

    assert_eq!(asked["params"], json!({ "url": "about:blank", "browserContextId": "C1", "newWindow": true }));
    assert_eq!(resumed["sessionId"], "S1");
    assert_eq!((tab.target(), tab.opened_by_page()), (&TargetId("T1".to_string()), false));
    let heard = events.recv().await.unwrap();
    assert_eq!((heard.params, heard.session), (json!({ "of": "T1" }), Some(SessionId("S1".to_string()))));
    assert!(events.recv().await.is_none(), "its events go on after it closed");
    assert_eq!(contexts.tab(tab.target()), None);
}

/// Every target the browser holds is let run, or it would hang, but a tab a page opens past the limit is closed first.
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_a_page_opens_past_the_limit_is_closed_without_running_and_anything_else_runs() {
    let (contexts, mut played, _client) = following().await;

    played.attaches("W", "worker", "service_worker", None);
    let mut asked = vec![played.command()];
    for tab in 0..=TABS_AT_ONCE {
        played.attaches(&format!("S{tab}"), &format!("T{tab}"), "page", Some("P"));
        asked.push(played.command());
    }
    asked.push(played.command());
    for command in &asked {
        played.say(&json!({ "id": command["id"], "result": {} }));
    }

    let settled: Vec<_> =
        asked.iter().map(|command| (command["method"].clone(), command["sessionId"].clone())).collect();
    let resumed = |session: &str| (json!("Runtime.runIfWaitingForDebugger"), json!(session));
    let expected: Vec<_> = std::iter::once(resumed("W"))
        .chain((0..TABS_AT_ONCE).map(|tab| resumed(&format!("S{tab}"))))
        .chain([(json!("Target.closeTarget"), Value::Null), resumed(&format!("S{TABS_AT_ONCE}"))])
        .collect();
    assert_eq!(settled, expected, "the tab past the limit is closed before it's let run, so it never loads");
    assert_eq!(asked[TABS_AT_ONCE + 1]["params"]["targetId"], format!("T{TABS_AT_ONCE}"));
    let ten = || contexts.tabs(&ContextId("C1".to_string())).len() == TABS_AT_ONCE;
    waiting::task::until(Duration::from_secs(10), "the tabs that ran weren't listed", ten).await;
}
