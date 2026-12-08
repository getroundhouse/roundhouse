//! An agent's calls of the browser's tools, as its worker asks them, with a stand-in for Chrome, which says what it was
//! asked, and of which tab.

use std::sync::Arc;

use protocol::attachment::MediaType;
use protocol::capability::settings::Settings;
use protocol::client::ErrorCode;
use protocol::model::{AgentKind, AskKey, HubSettingsChange, Session, SessionId, Workspace, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::worker::{
    AskReply, BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, FormField, ScrollDirection, UseBrowser,
    WorkerAsk,
};
use serde_json::Value;

use super::super::Hub;
use crate::browser_sessions::tests::stand_in::{Record, stopped, with_a_stand_in};
use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_stand_in_workers};
use crate::worker_link::WorkerLink;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// An address the stand-in for Chrome shows `file:///etc/hosts` for, as a tab that went back to it would.
const GOES_TO_A_FILE: &str = "https://goes-to-a-file.invalid/";

async fn turn_browser(hub: &Hub, on: bool) {
    hub.hub_configure(HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }).await.unwrap();
}

/// What the tool said, as the worker of `workspace` would hear it for `chat`.
async fn call(hub: &Arc<Hub>, workspace: &WorkspaceId, chat: &SessionId, tool: BrowserTool) -> BrowserAnswer {
    keyed_call(hub, workspace, chat, tool, None).await
}

async fn keyed_call(
    hub: &Arc<Hub>,
    workspace: &WorkspaceId,
    chat: &SessionId,
    tool: BrowserTool,
    key: Option<AskKey>,
) -> BrowserAnswer {
    let ask = WorkerAsk::Browser(UseBrowser { tool, key });
    let reply = hub.answer_ask(workspace, &WorkerLink::unconnected(), chat.clone(), ask).await.unwrap();
    let AskReply::Browser(answer) = reply else { panic!("not the browser's answer: {reply:?}") };
    answer
}

async fn another_chat(hub: &Arc<Hub>, workspace: &Workspace) -> Session {
    let unchanged = Settings::default();
    hub.session_create(workspace.id.clone(), AgentKind::Claude, unchanged, None).await.unwrap()
}

/// The tab of each screenshot the stand-in was asked for, in turn.
fn screenshots_of(record: &Record) -> Vec<Value> {
    let lines = record.lines().into_iter().filter(|line| line["method"] == "Page.captureScreenshot");
    lines.map(|line| line["target"].clone()).collect()
}

/// Stops the browser, as the hub does as it stops, and waits for the stand-in to have gone.
async fn stop(hub: &Hub, record: &Record) {
    hub.browser.stop().await;
    for browser in record.browsers() {
        stopped(browser).await;
    }
}

/// The workspace is the one the worker's connection is for, and the chat has to be one of its, so nothing a worker asks
/// reaches another workspace's session.
#[tokio::test]
async fn an_agent_sees_its_own_chats_tab_and_lists_only_its_own_workspaces_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;
    let b = another_chat(&hub, &w).await;
    let (v, elsewhere) = a_chat(&hub).await;

    let shot = call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    call(&hub, &v.id, &elsewhere.id, BrowserTool::TakeScreenshot).await;
    let listed = call(&hub, &w.id, &b.id, BrowserTool::Tabs { switch: None }).await;
    let ask = WorkerAsk::Browser(UseBrowser { tool: BrowserTool::TakeScreenshot, key: None });
    let refused = hub.answer_ask(&v.id, &WorkerLink::unconnected(), a.id.clone(), ask).await.unwrap_err();
    let (tabs, others) = (hub.browser.tabs(&w.id), hub.browser.tabs(&v.id));
    stop(&hub, &record).await;

    let image = shot.image.expect("a screenshot");
    assert_eq!(image.media_type, MediaType::Png);
    assert!(image.data.as_slice().starts_with(PNG_SIGNATURE), "{:?}", image.data);
    assert_eq!(shot.text, "The chat's tab as it shows now: \"about:blank\" at about:blank.");
    assert!(!shot.failed);
    let summaries = [shot.summary.as_deref(), listed.summary.as_deref()];
    assert_eq!(summaries, [Some("Took a screenshot"), Some("Listed the tabs")], "a blank page has no site to say");
    let [a_tab, b_tab] = [&tabs[0], &tabs[1]].map(|tab| tab.target().0.clone());
    assert_eq!(screenshots_of(&record), [Value::from(a_tab.clone()), Value::from(others[0].target().0.clone())]);
    assert!(listed.text.contains(&format!("\n- {a_tab}: \"about:blank\" at about:blank")), "{}", listed.text);
    assert!(listed.text.contains(&format!("\n- {b_tab} (this chat's): ")), "{}", listed.text);
    assert!(!listed.text.contains(&others[0].target().0), "another workspace's tab: {}", listed.text);
    assert_eq!(tabs.len(), 2);
    assert_eq!(refused.code, ErrorCode::NotFound, "{refused:?}");
}

#[tokio::test]
async fn a_chat_switched_to_another_of_its_workspaces_tabs_screenshots_that_one_and_cant_switch_to_another_workspaces()
{
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;
    let b = another_chat(&hub, &w).await;
    let (v, elsewhere) = a_chat(&hub).await;
    call(&hub, &w.id, &b.id, BrowserTool::TakeScreenshot).await;
    call(&hub, &v.id, &elsewhere.id, BrowserTool::TakeScreenshot).await;
    let (b_tab, other) = (hub.browser.tabs(&w.id)[0].target().0.clone(), hub.browser.tabs(&v.id)[0].target().0.clone());

    let switched = call(&hub, &w.id, &a.id, BrowserTool::Tabs { switch: Some(BrowserTabId::new(&b_tab)) }).await;
    call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    let refused = call(&hub, &w.id, &a.id, BrowserTool::Tabs { switch: Some(BrowserTabId::new(&other)) }).await;
    stop(&hub, &record).await;

    assert_eq!(
        switched.text,
        format!("This chat acts on tab {b_tab} from now on, which shows \"about:blank\" at about:blank.")
    );
    assert!(!switched.failed);
    assert_eq!(screenshots_of(&record)[2], Value::from(b_tab), "a's screenshot was of b's tab");
    assert!(refused.failed);
    assert_eq!(refused.text, "Couldn't switch tabs: the workspace's session has no such tab.");
    let summaries = [switched.summary.as_deref(), refused.summary.as_deref()];
    assert_eq!(summaries, [Some("Switched to a tab"), Some("Couldn't switch tabs")]);
}

/// A worker that listed the browser's tools as the browser was on still asks once it's off, and is told why it can't,
/// with nothing started. A chat that acts again once it's on is told its session is a new one.
#[tokio::test]
async fn once_the_browser_is_turned_off_a_call_fails_saying_so_and_once_its_on_again_the_chat_is_told_its_session_is_new()
 {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    let (w, a) = a_chat(&hub).await;

    let never_on = call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    let started_while_off = record.browsers();
    turn_browser(&hub, true).await;
    call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    turn_browser(&hub, false).await;
    let off = call(&hub, &w.id, &a.id, BrowserTool::Tabs { switch: None }).await;
    turn_browser(&hub, true).await;
    let again = call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    let after = call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    stop(&hub, &record).await;
    // Read once every browser has stopped, since one stopping writes as it goes.
    let started = record.browsers();

    let off_words = "the hub's browser is off, until a person turns it on in Roundhouse's Settings.";
    assert_eq!(never_on.summary.as_deref(), Some("Couldn't take a screenshot"), "with no tab to name a site of");
    assert_eq!((never_on.failed, never_on.text), (true, format!("Couldn't take a screenshot: {off_words}")));
    assert_eq!(never_on.image, None);
    assert_eq!(started_while_off, Vec::<u32>::new(), "Chrome started while the browser was off");
    assert_eq!((off.failed, off.text), (true, format!("Couldn't list the tabs: {off_words}")));
    assert_eq!(started.len(), 2, "one as it was turned on, one as it was on again, and none while it was off");
    let told = "The workspace's browser session was closed, since a person turned the hub's browser off, so this is a \
                new one: what the pages kept, such as sign-ins, and the tabs they opened are gone, and this chat has a \
                new tab.\n\n";
    assert!(again.text.starts_with(told), "{}", again.text);
    assert!(again.image.is_some());
    assert!(!after.text.starts_with(told), "told only once: {}", after.text);
}

#[tokio::test]
async fn a_tool_of_a_newer_workers_is_refused_as_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (w, a) = a_chat(&hub).await;

    let ask = WorkerAsk::Browser(UseBrowser { tool: BrowserTool::Unknown, key: None });
    let refused = hub.answer_ask(&w.id, &WorkerLink::unconnected(), a.id, ask).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Unsupported, "{refused:?}");
}

/// Chrome opens a file of the hub's machine, or its own pages, if it's asked to, so the hub never asks it to, and doesn't
/// so much as start it for such a call.
#[tokio::test]
async fn a_navigation_to_an_address_that_isnt_http_or_https_is_refused_with_nothing_sent_to_chrome() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;

    let mut refused = Vec::new();
    for url in ["file:///etc/hosts", "chrome://version", "about:blank", "example.com"] {
        refused.push(call(&hub, &w.id, &a.id, BrowserTool::Navigate { url: url.to_string() }).await);
    }
    hub.browser.stop().await;

    assert!(refused.iter().all(|answer| answer.failed), "{refused:?}");
    assert_eq!(
        refused[0].text,
        "Didn't open \"file:///etc/hosts\", which is a `file:` address: the browser opens only `http` and `https` \
         addresses."
    );
    assert!(refused[1].text.contains("is a `chrome:` address"), "{}", refused[1].text);
    assert!(refused[3].text.contains("isn't an address"), "{}", refused[3].text);
    let summaries: Vec<_> = refused.iter().map(|answer| answer.summary.as_deref()).collect();
    assert_eq!(summaries, [Some("Couldn't open the address"); 4]);
    assert_eq!(record.browsers(), Vec::<u32>::new(), "Chrome started");
}

/// A key that isn't one is refused as an address that isn't `http` or `https` is, before Chrome is so much as started.
#[tokio::test]
async fn a_key_that_isnt_ones_name_is_refused_with_nothing_sent_to_chrome() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;

    let refused = call(&hub, &w.id, &a.id, BrowserTool::PressKey { key: "Hyper+q".to_string() }).await;
    hub.browser.stop().await;

    assert!(refused.failed);
    assert!(refused.text.starts_with("\"Hyper+q\" isn't a key's name."), "{}", refused.text);
    assert_eq!(refused.summary.as_deref(), Some("Couldn't press Hyper+q"));
    assert_eq!(record.browsers(), Vec::<u32>::new(), "Chrome started");
}

#[tokio::test]
async fn answering_a_dialog_when_none_is_open_says_so_with_nothing_sent_to_chrome() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;

    call(&hub, &w.id, &a.id, BrowserTool::Navigate { url: "https://example.com/".to_string() }).await;
    let sent_before = record.lines().len();
    let answered = call(&hub, &w.id, &a.id, BrowserTool::HandleDialog { accept: true, prompt_text: None }).await;
    let sent = record.lines().split_off(sent_before);
    stop(&hub, &record).await;

    assert_eq!(
        (answered.failed, answered.text.as_str()),
        (true, "The page has no dialog open, so there's nothing to answer.")
    );
    assert_eq!(answered.summary.as_deref(), Some("Couldn't accept the dialog"));
    let methods: Vec<&str> = sent.iter().filter_map(|line| line["method"].as_str()).collect();
    assert!(methods.iter().all(|method| *method == "Target.getTargetInfo"), "sent to Chrome: {methods:?}");
}

/// A tab can come to show a file of the hub's machine only by going back to one, which a stand-in's tab given
/// [`GOES_TO_A_FILE`] does at once. No tool says anything of it, sends Chrome anything that reads it, or acts on it, but
/// `navigate`, which leaves it.
#[tokio::test]
async fn no_tool_reads_or_acts_on_a_tab_at_an_address_the_browser_doesnt_open_but_navigate_which_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;
    let navigate = |url: &str| BrowserTool::Navigate { url: url.to_string() };
    let first = BrowserElement::new(1);
    let typing = BrowserTool::Type { element: first, text: "usb c cable".to_string(), submit: true };
    let filling = FormField { element: first, value: "true".to_string() };

    let went = call(&hub, &w.id, &a.id, navigate(GOES_TO_A_FILE)).await;
    let sent_before = record.lines().len();
    let refused = [
        call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await,
        call(&hub, &w.id, &a.id, BrowserTool::Snapshot { find: None }).await,
        call(&hub, &w.id, &a.id, BrowserTool::Evaluate { function: "() => document.body.innerText".to_string() }).await,
        call(&hub, &w.id, &a.id, BrowserTool::Click { element: first }).await,
        call(&hub, &w.id, &a.id, typing).await,
        call(&hub, &w.id, &a.id, BrowserTool::FillForm { fields: vec![filling] }).await,
        call(&hub, &w.id, &a.id, BrowserTool::PressKey { key: "Enter".to_string() }).await,
        call(&hub, &w.id, &a.id, BrowserTool::Scroll { direction: ScrollDirection::Down }).await,
        call(&hub, &w.id, &a.id, BrowserTool::HandleDialog { accept: true, prompt_text: None }).await,
    ];
    let listed = call(&hub, &w.id, &a.id, BrowserTool::Tabs { switch: None }).await;
    let sent = record.lines().split_off(sent_before);
    let left = call(&hub, &w.id, &a.id, navigate("https://example.com/")).await;
    let shot = call(&hub, &w.id, &a.id, BrowserTool::TakeScreenshot).await;
    let back = call(&hub, &w.id, &a.id, BrowserTool::NavigateBack).await;
    stop(&hub, &record).await;

    let not_shown = "The tab shows an address the browser doesn't open, which only `http` and `https` addresses are, so \
                     nothing of it is returned or done. `navigate` to an `http` or `https` address leaves it.";
    for answer in [&went, &back].into_iter().chain(&refused) {
        assert_eq!((answer.failed, answer.text.as_str(), &answer.image), (true, not_shown, &None));
    }
    let methods: Vec<&str> = sent.iter().filter_map(|line| line["method"].as_str()).collect();
    assert!(methods.iter().all(|method| *method == "Target.getTargetInfo"), "sent to Chrome: {methods:?}");
    assert!(listed.text.contains(": an address the browser doesn't open"), "{}", listed.text);
    assert!(!listed.text.contains("file:"), "{}", listed.text);
    assert!(left.text.starts_with("Loaded \"https://example.com/\" at https://example.com/."), "{}", left.text);
    let summaries = [&went, &left, &shot, &back].map(|answer| answer.summary.as_deref());
    let went_to = Some("Couldn't open goes-to-a-file.invalid");
    assert_eq!(
        summaries,
        [went_to, Some("Opened example.com"), Some("Took a screenshot of example.com"), Some("Couldn't go back")]
    );
    for answer in &refused {
        assert!(answer.summary.as_ref().is_some_and(|said| said.starts_with("Couldn't ")), "{:?}", answer.summary);
    }
    assert!(shot.image.is_some(), "{}", shot.text);
    let went_back = record.lines().into_iter().filter(|line| line["method"] == "Page.navigateToHistoryEntry").count();
    assert_eq!(went_back, 0, "went back to the file");
}

/// A worker asks again with the same key when its connection to the hub dropped before the answer came, so a script
/// that changes the page, or a key pressed, isn't done twice.
#[tokio::test]
async fn a_call_asked_again_with_its_key_is_sent_to_chrome_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    turn_browser(&hub, true).await;
    let (w, a) = a_chat(&hub).await;
    let evaluate = || BrowserTool::Evaluate { function: "() => document.title".to_string() };
    let press = || BrowserTool::PressKey { key: "Enter".to_string() };
    let key = |id: &str| Some(AskKey::from(id));

    let (first, again) = tokio::join!(
        keyed_call(&hub, &w.id, &a.id, evaluate(), key("toolu_1")),
        keyed_call(&hub, &w.id, &a.id, evaluate(), key("toolu_1"))
    );
    let after = keyed_call(&hub, &w.id, &a.id, evaluate(), key("toolu_1")).await;
    let unkeyed = call(&hub, &w.id, &a.id, evaluate()).await;
    let evaluated = record.lines().into_iter().filter(|line| line["method"] == "Runtime.evaluate").count();
    let (pressed, pressed_again) = tokio::join!(
        keyed_call(&hub, &w.id, &a.id, press(), key("toolu_2")),
        keyed_call(&hub, &w.id, &a.id, press(), key("toolu_2"))
    );
    let pressed_after = keyed_call(&hub, &w.id, &a.id, press(), key("toolu_2")).await;
    stop(&hub, &record).await;

    assert_eq!(evaluated, 2, "once for the key, and once unkeyed");
    assert!(first.text.starts_with("The function returned:\n\n{"), "{}", first.text);
    assert_eq!([again.text, after.text, unkeyed.text], [(); 3].map(|()| first.text.clone()));
    assert_eq!(first.summary.as_deref(), Some("Ran JavaScript"));
    assert_eq!(again.summary, first.summary, "what the first did is said again, summary and all");
    let keys = record.lines().into_iter().filter(|line| line["method"] == "Input.dispatchKeyEvent").count();
    assert_eq!(keys, 2, "the key pressed once, down and up");
    assert!(pressed.text.starts_with("The tab still shows"), "{}", pressed.text);
    assert_eq!([pressed_again.text, pressed_after.text], [(); 2].map(|()| pressed.text.clone()));
}

/// A running agent keeps the tools it was launched with, so only one launched after the setting changed has them or
/// not. *Unconfirmed:* the decision record leaves giving them to agents already running to later.
#[tokio::test]
async fn an_agent_is_given_the_browsers_tools_only_if_its_launched_while_the_browser_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let mut given = Vec::new();

    for on in [false, true, false] {
        turn_browser(&hub, on).await;
        let (_, chat) = a_chat(&hub).await;
        given.push(a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await.browser);
    }
    hub.browser.stop().await;

    assert_eq!(given, [false, true, false]);
}
