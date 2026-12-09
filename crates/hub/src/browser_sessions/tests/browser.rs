//! The sessions with a stand-in for Chrome, which keeps contexts and tabs as Chrome does and says what it was asked.
//! Time is moved on tokio's clock, paused only while it's moved, since the stand-in answers in real time.

use std::time::Duration;

use browser::Key;
use process::testing::is_running;
use process::{Signal, signal_group};
use protocol::model::{SessionId, WorkspaceId};

use super::stand_in::{LIMIT, stopped, turned_on, with_a_stand_in};
use crate::browser_sessions::table::{AT_ONCE, UNUSED_FOR};
use crate::browser_sessions::tools::CALL_LIMIT;
use crate::browser_sessions::{BrowserCall, BrowserError, BrowserSessions, ChatTab, Closed};

pub(super) async fn chat_tab(sessions: &BrowserSessions, workspace: &str, chat: &str) -> ChatTab {
    sessions.chat_tab(&workspace.into(), &chat.into()).await.unwrap()
}

/// Moves tokio's clock on by `by`, paused meanwhile, so the hub's timers due by then fire.
pub(super) async fn later(by: Duration) {
    tokio::time::pause();
    tokio::time::advance(by).await;
    tokio::time::resume();
}

#[tokio::test]
async fn a_workspace_has_one_session_with_a_tab_for_each_chat_and_another_workspace_a_separate_one() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());

    let a = chat_tab(&sessions, "w", "a").await;
    let b = chat_tab(&sessions, "w", "b").await;
    let elsewhere = chat_tab(&sessions, "v", "a").await;
    let a_again = chat_tab(&sessions, "w", "a").await;
    let listed = sessions.tabs(&"w".into());
    sessions.stop().await;

    assert_eq!(a.tab.context(), b.tab.context());
    assert_ne!(a.tab.context(), elsewhere.tab.context());
    assert_ne!(a.tab, b.tab);
    assert_eq!(a_again.tab, a.tab);
    assert_eq!(listed, [a.tab.clone(), b.tab]);
    let told = [a.closed_before, elsewhere.closed_before, a_again.closed_before];
    assert_eq!(told, [None; 3], "no session was closed under them");
    assert_eq!(record.browsers().len(), 1, "one browser for every session");
    assert!(!dir.path().join("browser/profile").exists());
}

/// Each opens a tab, since neither finds one, and the second to open one closes the tab it opened. Another chat opens
/// the workspace's session first. A call that waited for the session to open could find the other call's tab there
/// already, and open none.
#[tokio::test]
async fn two_first_calls_of_a_chat_at_once_leave_it_one_tab() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    chat_tab(&sessions, "w", "b").await;

    let (first, second) = tokio::join!(chat_tab(&sessions, "w", "a"), chat_tab(&sessions, "w", "a"));
    sessions.stop().await;

    assert_eq!(first.tab, second.tab);
    let closed = record.lines().into_iter().filter(|line| line["method"] == "Target.closeTarget");
    let closed: Vec<_> = closed.map(|line| line["params"]["targetId"].clone()).collect();
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert_ne!(closed[0], first.tab.target().0.as_str());
}

/// One call acts on a tab at a time, whichever chat's it is. A key pressed holds it for the second it waits to see
/// whether a page loads, since the stand-in's never does. The time a call waits for the tab counts against that call's
/// limit, moved on tokio's clock.
#[tokio::test]
async fn a_call_on_a_tab_another_call_is_acting_on_waits_for_it_and_fails_saying_so_once_its_time_is_up() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let (w, a, b) = (WorkspaceId::from("w"), SessionId::from("a"), SessionId::from("b"));
    let tab = chat_tab(&sessions, "w", "a").await.tab;
    sessions.switch(&w, &b, tab.target()).unwrap();
    let press = || BrowserCall::PressKey { key: Key::parse("Enter").unwrap(), given: "Enter".to_string() };
    let methods = |from: usize| -> Vec<String> {
        let lines = record.lines().into_iter().skip(from);
        lines.filter_map(|line| line["method"].as_str().map(str::to_string)).collect()
    };

    let (pressed, shot) = tokio::join!(
        sessions.use_tool(&w, &a, press(), None),
        sessions.use_tool(&w, &b, BrowserCall::TakeScreenshot, None)
    );
    let in_turn = methods(0);
    let sent_before = record.lines().len();
    let (_, held_out, while_held) = tokio::join!(
        sessions.use_tool(&w, &a, press(), None),
        sessions.use_tool(&w, &b, BrowserCall::TakeScreenshot, None),
        async {
            // Read once the key's call waits, with nothing sent, so no line is being written.
            waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
            let sent = methods(sent_before);
            later(CALL_LIMIT).await;
            sent
        }
    );
    sessions.stop().await;

    assert!(!pressed.failed && !shot.failed, "{pressed:?} {shot:?}");
    let shot_at = in_turn.iter().position(|method| method == "Page.captureScreenshot").unwrap();
    let pressed_until = in_turn.iter().rposition(|method| method == "Network.disable").unwrap();
    assert!(shot_at > pressed_until, "the screenshot was taken as the key's call acted: {in_turn:?}");
    let pressed_while_held = while_held.iter().filter(|method| *method == "Input.dispatchKeyEvent").count();
    assert_eq!(pressed_while_held, 2, "the key's call wasn't waiting as the clock moved: {while_held:?}");
    assert!(!while_held.iter().any(|method| method == "Page.captureScreenshot"), "taken as the key's call acted");
    let said = "Couldn't take a screenshot: another call was still acting on the tab, which takes one call at a time, \
                so this one did nothing.";
    assert_eq!((held_out.failed, held_out.text.as_str()), (true, said));
    assert_eq!((held_out.summary.as_deref(), held_out.image), (Some("Couldn't take a screenshot"), None));
}

#[tokio::test]
async fn a_ninth_session_closes_the_one_used_longest_ago_and_its_chat_is_told_as_it_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let mut first_tabs = Vec::new();
    for workspace in 0..AT_ONCE {
        first_tabs.push(chat_tab(&sessions, &format!("w{workspace}"), "a").await);
    }
    chat_tab(&sessions, "w0", "a").await;

    chat_tab(&sessions, "w-ninth", "a").await;
    let closed = record.closed();
    let told = chat_tab(&sessions, "w1", "a").await;
    let told_again = chat_tab(&sessions, "w1", "a").await;
    sessions.stop().await;

    assert_eq!(closed, [first_tabs[1].tab.context().clone()]);
    assert_eq!((told.closed_before, told_again.closed_before), (Some(Closed::AtTheLimit), None));
    assert_ne!(told.tab.context(), first_tabs[1].tab.context());
}

/// An agent names a tab by its target's ID, so one of another workspace's is refused like one that isn't there.
#[tokio::test]
async fn a_chat_switched_to_another_of_its_workspaces_tabs_acts_on_it_and_never_on_another_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let (a, b) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "w", "b").await);
    let elsewhere = chat_tab(&sessions, "v", "a").await;

    let switched = sessions.switch(&"w".into(), &"a".into(), b.tab.target()).unwrap();
    let refused = sessions.switch(&"w".into(), &"b".into(), elsewhere.tab.target());
    let unopened = sessions.switch(&"u".into(), &"a".into(), a.tab.target());
    let (a_now, b_now) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "w", "b").await);
    sessions.stop().await;

    assert_eq!(switched, b.tab);
    assert!(matches!(refused, Err(BrowserError::NoSuchTab)), "{refused:?}");
    assert!(matches!(unopened, Err(BrowserError::NoSuchTab)), "{unopened:?}");
    assert_eq!((a_now.tab, b_now.tab), (b.tab.clone(), b.tab));
}

/// Its own clock's, so it isn't waited out. *Unconfirmed:* 30 minutes.
#[tokio::test]
async fn a_session_unused_for_30_minutes_closes_and_with_none_open_the_browser_stops_until_one_is_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let first = chat_tab(&sessions, "w", "a").await;
    let browser = record.browsers()[0];

    later(UNUSED_FOR.saturating_sub(Duration::from_mins(1))).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(200)).await;
    let open_before = is_running(browser) && record.closed().is_empty();
    later(Duration::from_mins(1)).await;
    stopped(browser).await;
    let closed = record.closed();
    let again = chat_tab(&sessions, "w", "a").await;
    sessions.stop().await;

    assert!(open_before, "it closed before 30 minutes");
    assert_eq!(closed, [first.tab.context().clone()]);
    assert_eq!(again.closed_before, Some(Closed::Unused));
    assert_eq!(record.browsers().len(), 2, "the browser didn't start again");
}

#[tokio::test]
async fn once_the_browser_exits_the_next_ask_starts_it_again_and_each_chat_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    let (a, b) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "w", "b").await);
    let browser = record.browsers()[0];

    signal_group(browser, Signal::Kill);
    waiting::task::until(LIMIT, "the hub never heard the browser exit", || !sessions.browser_runs()).await;
    let (a_again, b_again) = (chat_tab(&sessions, "w", "a").await, chat_tab(&sessions, "w", "b").await);
    let browsers = record.browsers();
    sessions.stop().await;

    assert_eq!(
        (a_again.closed_before, b_again.closed_before),
        (Some(Closed::BrowserExited), Some(Closed::BrowserExited))
    );
    assert_ne!(a_again.tab.context(), a.tab.context());
    assert_eq!(a_again.tab.context(), b_again.tab.context());
    assert_ne!((&a_again.tab, &b_again.tab), (&a.tab, &b.tab));
    assert_eq!(browsers.len(), 2);
}

#[tokio::test]
async fn once_the_hub_stops_its_browser_has_stopped_and_no_session_opens() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = turned_on(dir.path());
    chat_tab(&sessions, "w", "a").await;

    sessions.stop().await;
    let running = is_running(record.browsers()[0]);
    let asked = sessions.chat_tab(&"w".into(), &"a".into()).await;

    assert!(!running);
    assert!(matches!(asked, Err(BrowserError::Stopping)), "{asked:?}");
    assert!(!dir.path().join("browser/profile").exists());
    let asked: Vec<_> = record.lines().iter().filter_map(|line| line["method"].as_str().map(str::to_string)).collect();
    assert_eq!(asked.last().map(String::as_str), Some("Browser.close"));
}
