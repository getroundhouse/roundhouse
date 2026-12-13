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

    fn attaches(&mut self, session: &str, target: &str, kind: &str, opener: Option<(&str, bool)>) {
        let info = json!({
            "targetId": target, "type": kind, "browserContextId": "C1",
            "openerId": opener.map(|(id, _)| id), "canAccessOpener": opener.is_some_and(|(_, access)| access)
        });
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

/// Chrome has answered the navigation and can read the new page, but the tab hasn't heard
/// `Page.frameNavigated` by the time it has to read.
#[tokio::test(flavor = "multi_thread")]
async fn a_navigation_with_a_new_loader_is_still_loading_until_the_tab_hears_of_the_document() {
    use crate::{Load, Openable, Reading};

    let (contexts, mut played, _client) = following().await;
    played.attaches("S1", "T1", "page", None);
    for method in ["Page.enable", "Page.setLifecycleEventsEnabled", "Runtime.runIfWaitingForDebugger"] {
        played.answer(method, &json!({}));
    }
    let tab = waiting::task::until_ok(SENT_WITHIN, || {
        contexts.tab(&TargetId("T1".to_owned())).ok_or("the tab hasn't started")
    })
    .await;
    let address = "https://example.org/slow";
    let reading = Reading { longest_address: 100 };
    let to = Openable::parse(address).unwrap();

    let navigating = tokio::spawn(async move {
        // Give the call only the time it reserves for reading.
        tab.navigate(&to, reading, tokio::time::Instant::now() + Duration::from_secs(2)).await
    });
    played.answer("Network.enable", &json!({}));
    played.answer("Target.getTargetInfo", &json!({"targetInfo": {"url": "about:blank", "title": ""}}));
    played.answer("Page.navigate", &json!({"frameId": "T1", "loaderId": "new"}));
    let read = json!({
        "address": address, "title": "Slow", "text": "The start",
        "status": 200, "challenge": false, "refused": false
    });
    loop {
        let command = played.command();
        let result = match command["method"].as_str() {
            Some("Target.getTargetInfo") => json!({"targetInfo": {"url": address, "title": "Slow"}}),
            Some("Runtime.evaluate") => json!({"result": {"value": read}}),
            Some("Network.disable") => json!({}),
            _ => panic!("unexpected command {command}"),
        };
        played.say(&json!({"id": command["id"], "result": result}));
        if command["method"] == "Network.disable" {
            break;
        }
    }
    let page = navigating.await.unwrap().unwrap();

    assert_eq!((page.load, page.text.as_deref()), (Load::StillLoading, Some("The start")));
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
    let watched =
        [played.answer("Page.enable", &json!({})), played.answer("Page.setLifecycleEventsEnabled", &json!({}))];
    let resumed = played.answer("Runtime.runIfWaitingForDebugger", &json!({}));
    let tab = opening.await.unwrap().unwrap();
    let mut events = tab.events();

    played.say(&json!({ "method": "Page.loadEventFired", "params": { "of": "T1" }, "sessionId": "S1" }));
    played.say(&json!({ "method": "Page.loadEventFired", "params": { "of": "another" }, "sessionId": "S9" }));
    played.say(&json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "S1", "targetId": "T1" } }));

    assert_eq!(asked["params"], json!({ "url": "about:blank", "browserContextId": "C1", "newWindow": true }));
    assert_eq!(watched.map(|watching| watching["sessionId"].clone()), [json!("S1"), json!("S1")], "before it runs");
    assert_eq!(resumed["sessionId"], "S1");
    assert_eq!((tab.target(), tab.opened_by_page()), (&TargetId("T1".to_string()), false));
    let heard = events.recv().await.unwrap();
    assert_eq!((heard.params, heard.session), (json!({ "of": "T1" }), Some(SessionId("S1".to_string()))));
    assert!(events.recv().await.is_none(), "its events go on after it closed");
    assert_eq!(contexts.tab(tab.target()), None);
}

/// Chrome can detach the excess tab before answering the close. The page still waiting in `window.open` has its own
/// session. A tab opened with `noopener` holds no page, and one whose opener has gone still has to close.
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_past_the_limit_closes_without_running_and_the_page_that_opened_it_resumes() {
    let (contexts, mut played, _client) = following().await;
    played.attaches("W", "worker", "service_worker", None);
    played.attaches("S0", "T0", "page", None);
    for tab in 1..TABS_AT_ONCE {
        played.attaches(&format!("S{tab}"), &format!("T{tab}"), "page", Some(("T0", true)));
    }
    // The tabs' commands can interleave. Each tab must be watched before it runs.
    let mut settled = Vec::new();
    while settled.len() < 1 + TABS_AT_ONCE * 3 {
        let command = played.command();
        played.say(&json!({ "id": command["id"], "result": {} }));
        settled.push(command);
    }
    let of = |session: &str| -> Vec<_> {
        settled
            .iter()
            .filter(|command| command["sessionId"] == session)
            .map(|command| command["method"].clone())
            .collect()
    };
    let watched_and_run = ["Page.enable", "Page.setLifecycleEventsEnabled", "Runtime.runIfWaitingForDebugger"];
    assert_eq!(of("W"), ["Runtime.runIfWaitingForDebugger"]);
    for tab in 0..TABS_AT_ONCE {
        assert_eq!(of(&format!("S{tab}")), watched_and_run, "S{tab}");
    }
    let context = ContextId("C1".to_string());
    waiting::task::until(SENT_WITHIN, "the tabs that ran weren't listed", || {
        contexts.tabs(&context).len() == TABS_AT_ONCE
    })
    .await;
    let tabs = contexts.tabs(&context);

    played.attaches("extra", "popup", "page", Some(("T1", true)));
    let close = played.command();
    assert_eq!(close["method"], "Target.closeTarget");
    assert_eq!(close["params"]["targetId"], "popup");
    played.say(
        &json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "extra", "targetId": "popup" } }),
    );
    played.say(&json!({ "id": close["id"], "result": { "success": true } }));
    let resumed = played.answer("Runtime.runIfWaitingForDebugger", &json!({}));

    assert_eq!(resumed["sessionId"], "S1");
    for (target, opener) in [("independent", ("T0", false)), ("orphan", ("gone", true))] {
        played.attaches(target, target, "page", Some(opener));
        let closed = played.answer("Target.closeTarget", &json!({ "success": true }));
        assert_eq!(closed["params"]["targetId"], target);
    }
    played.attaches("next", "service", "service_worker", None);
    assert_eq!(played.answer("Runtime.runIfWaitingForDebugger", &json!({}))["sessionId"], "next");
    assert_eq!(contexts.tabs(&context), tabs);
}
