//! An agent's calls of the browser's tools, as its worker asks them, with a stand-in for Chrome, which says what it was
//! asked, and of which tab.

use std::sync::Arc;

use protocol::attachment::MediaType;
use protocol::capability::settings::Settings;
use protocol::client::ErrorCode;
use protocol::model::{AgentKind, HubSettingsChange, Session, SessionId, Workspace, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::worker::{AskReply, BrowserAnswer, BrowserTabId, BrowserTool, UseBrowser, WorkerAsk};
use serde_json::Value;

use super::super::Hub;
use crate::browser_sessions::tests::stand_in::{Record, stopped, with_a_stand_in};
use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_stand_in_workers};
use crate::worker_link::WorkerLink;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

async fn turn_browser(hub: &Hub, on: bool) {
    hub.hub_configure(HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }).await.unwrap();
}

/// What the tool said, as the worker of `workspace` would hear it for `chat`.
async fn call(hub: &Arc<Hub>, workspace: &WorkspaceId, chat: &SessionId, tool: BrowserTool) -> BrowserAnswer {
    let ask = WorkerAsk::Browser(UseBrowser { tool });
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
    let ask = WorkerAsk::Browser(UseBrowser { tool: BrowserTool::TakeScreenshot });
    let refused = hub.answer_ask(&v.id, &WorkerLink::unconnected(), a.id.clone(), ask).await.unwrap_err();
    let (tabs, others) = (hub.browser.tabs(&w.id), hub.browser.tabs(&v.id));
    stop(&hub, &record).await;

    let image = shot.image.expect("a screenshot");
    assert_eq!(image.media_type, MediaType::Png);
    assert!(image.data.as_slice().starts_with(PNG_SIGNATURE), "{:?}", image.data);
    assert_eq!(shot.text, "The chat's tab as it shows now: \"about:blank\" at about:blank.");
    assert!(!shot.failed);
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

    let ask = WorkerAsk::Browser(UseBrowser { tool: BrowserTool::Unknown });
    let refused = hub.answer_ask(&w.id, &WorkerLink::unconnected(), a.id, ask).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Unsupported, "{refused:?}");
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
