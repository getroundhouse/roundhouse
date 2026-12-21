use std::io::{BufRead as _, BufReader, PipeWriter, Write as _};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::client::{Client, SessionId};
use crate::{Acted, Challenge, CommandError, Load, Openable, Reading};

/// How long the played browser waits for a command, so one that never comes fails the test rather than hanging it.
const SENT_WITHIN: Duration = waiting::LIMIT;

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

const ADDRESS: &str = "https://example.org/slow";
const INTERRUPTED: &str = "Inspected target navigated or closed";

async fn navigating(limit: Duration) -> (Played, Arc<Client>, tokio::task::JoinHandle<Result<Acted, CommandError>>) {
    let (contexts, mut played, client) = following().await;
    played.attaches("S1", "T1", "page", None);
    for method in ["Page.enable", "Page.setLifecycleEventsEnabled", "Runtime.runIfWaitingForDebugger"] {
        played.answer(method, &json!({}));
    }
    let tab = waiting::task::wait_ok(|| contexts.tab(&TargetId("T1".to_owned())).ok_or("the tab hasn't started")).await;
    let reading = Reading { longest_address: 100 };
    let to = Openable::parse(ADDRESS).unwrap();
    let task = tokio::spawn(async move { tab.navigate(&to, reading, tokio::time::Instant::now() + limit).await });
    played.answer("Network.enable", &json!({}));
    played.answer("Target.getTargetInfo", &json!({"targetInfo": {"url": "about:blank", "title": ""}}));
    played.answer("Page.navigate", &json!({"frameId": "T1", "loaderId": "new"}));
    (played, client, task)
}

impl Played {
    fn loaded(&mut self, loader: &str) {
        for (method, params) in [
            ("Page.frameStartedLoading", json!({"frameId": "T1"})),
            ("Page.frameNavigated", json!({"frame": {"id": "T1", "loaderId": loader, "url": ADDRESS}})),
            ("Page.frameStoppedLoading", json!({"frameId": "T1"})),
            ("Page.lifecycleEvent", json!({"frameId": "T1", "name": "networkAlmostIdle", "loaderId": loader})),
        ] {
            self.say(&json!({"sessionId": "S1", "method": method, "params": params}));
        }
    }

    fn refuse_read(&mut self, read: &Value, message: &str) {
        assert_eq!(read["method"], "Runtime.evaluate");
        self.say(&json!({"id": read["id"], "error": {"code": -32000, "message": message}}));
    }

    fn challenge(&mut self) {
        let challenge = json!({
            "address": ADDRESS, "title": "Just a moment...", "text": "Verifying", "loading": false,
            "status": 403, "challenge": true, "refused": false
        });
        self.answer("Runtime.evaluate", &json!({"result": {"value": challenge}}));
    }

    fn answer_read(&mut self, title: &str, text: &str, loading: bool) {
        let read = json!({
            "address": ADDRESS, "title": title, "text": text, "loading": loading,
            "status": 200, "challenge": false, "refused": false
        });
        self.answer("Runtime.evaluate", &json!({"result": {"value": read}}));
    }

    fn shows(&mut self, title: &str, text: &str) {
        self.answer_read(title, text, false);
        self.answer("Target.getTargetInfo", &json!({"targetInfo": {"url": ADDRESS, "title": title}}));
        self.answer("Network.disable", &json!({}));
    }
}

/// Chrome has answered the navigation and can read the new page, but the tab hasn't heard
/// `Page.frameNavigated` by the time it has to read.
#[tokio::test(flavor = "multi_thread")]
async fn a_navigation_with_a_new_loader_is_still_loading_until_the_tab_hears_of_the_document() {
    // Give the call only the time it reserves for reading.
    let (mut played, _client, task) = navigating(Duration::from_secs(2)).await;
    played.shows("Slow", "The start");
    let page = task.await.unwrap().unwrap();

    assert_eq!((page.load, page.text.as_deref()), (Load::StillLoading, Some("The start")));
}

/// The first read and a later check of a challenge can both lose their document. Only the text read
/// repeats, even when the replacement keeps the same address.
#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_read_follows_the_new_document_without_navigating_again() {
    let (mut played, _client, task) = navigating(SENT_WITHIN).await;
    played.loaded("new");
    let first = played.command();
    played.refuse_read(&first, INTERRUPTED);
    played.loaded("verification");
    played.challenge();
    played.loaded("checking");
    let check = played.command();
    played.loaded("behind");
    played.refuse_read(&check, INTERRUPTED);
    played.shows("Behind", "After");
    let page = task.await.unwrap().unwrap();

    assert_eq!((page.load, page.challenge, page.refused), (Load::NewPage, Some(Challenge::WaitedOut), None));
    assert_eq!((page.showing.title.as_str(), page.text.as_deref()), ("Behind", Some("After")));
}

/// A check can read the next document before the tab hears its navigation events, even at the same address.
#[tokio::test(flavor = "multi_thread")]
async fn a_challenge_check_that_reads_the_next_title_before_the_body_waits_for_the_page() {
    let (mut played, _client, task) = navigating(SENT_WITHIN).await;
    played.loaded("new");
    played.challenge();
    played.loaded("checking");
    played.answer_read("Behind", "", true);
    played.loaded("behind");
    played.shows("Behind", "After");
    let page = task.await.unwrap().unwrap();

    assert_eq!((page.load, page.challenge, page.refused), (Load::NewPage, Some(Challenge::WaitedOut), None));
    assert_eq!((page.showing.title.as_str(), page.text.as_deref()), ("Behind", Some("After")));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_new_main_document_can_recover_an_interrupted_read() {
    // No time left to wait for a new document. A frame in the page navigating doesn't count.
    let (mut played, _client, task) = navigating(Duration::from_secs(2)).await;
    let read = played.command();
    played.say(&json!({
        "sessionId": "S1", "method": "Page.frameNavigated",
        "params": {"frame": {"id": "child", "parentId": "T1"}}
    }));
    played.refuse_read(&read, INTERRUPTED);
    played.answer("Network.disable", &json!({}));
    assert!(matches!(task.await.unwrap(), Err(CommandError::Refused { message, .. }) if message == INTERRUPTED));

    let (mut played, _client, task) = navigating(SENT_WITHIN).await;
    played.loaded("new");
    let read = played.command();
    played.loaded("another");
    played.refuse_read(&read, "Another refusal");
    played.answer("Network.disable", &json!({}));
    assert!(matches!(task.await.unwrap(), Err(CommandError::Refused { message, .. }) if message == "Another refusal"));

    let (mut played, _client, task) = navigating(SENT_WITHIN).await;
    played.loaded("new");
    let read = played.command();
    played.refuse_read(&read, INTERRUPTED);
    played.say(&json!({"method": "Target.detachedFromTarget", "params": {"sessionId": "S1", "targetId": "T1"}}));
    let error = task.await.unwrap().unwrap_err();
    assert!(
        matches!(error, CommandError::Closed)
            || matches!(error, CommandError::Refused { message, .. } if message == INTERRUPTED)
    );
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
    waiting::task::wait("the tabs that ran weren't listed", || contexts.tabs(&context).len() == TABS_AT_ONCE).await;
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
