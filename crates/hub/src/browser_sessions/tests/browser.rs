//! The sessions with a stand-in for Chrome, which keeps contexts and tabs as Chrome does and says what it was asked.
//! Time is moved on tokio's clock, paused only while it's moved, since the stand-in answers in real time.

use std::time::Duration;

use process::testing::is_running;
use process::{Signal, signal_group};

use super::stand_in::{LIMIT, stopped, with_a_stand_in};
use crate::browser_sessions::table::{AT_ONCE, UNUSED_FOR};
use crate::browser_sessions::{BrowserError, BrowserSessions, ChatTab, Closed};

async fn chat_tab(sessions: &BrowserSessions, workspace: &str, chat: &str) -> ChatTab {
    sessions.chat_tab(&workspace.into(), &chat.into()).await.unwrap()
}

/// Moves tokio's clock on by `by`, paused meanwhile, so the hub's timers due by then fire.
async fn later(by: Duration) {
    tokio::time::pause();
    tokio::time::advance(by).await;
    tokio::time::resume();
}

#[tokio::test]
async fn a_workspace_has_one_session_with_a_tab_for_each_chat_and_another_workspace_a_separate_one() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = BrowserSessions::new(dir.path().join("browser"));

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

#[tokio::test]
async fn a_ninth_session_closes_the_one_used_longest_ago_and_its_chat_is_told_as_it_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let record = with_a_stand_in(dir.path());
    let sessions = BrowserSessions::new(dir.path().join("browser"));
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
    let sessions = BrowserSessions::new(dir.path().join("browser"));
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
    let sessions = BrowserSessions::new(dir.path().join("browser"));
    let first = chat_tab(&sessions, "w", "a").await;
    let browser = record.browsers()[0];

    later(UNUSED_FOR.saturating_sub(Duration::from_secs(1))).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(200)).await;
    let open_before = is_running(browser) && record.closed().is_empty();
    later(Duration::from_secs(1)).await;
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
    let sessions = BrowserSessions::new(dir.path().join("browser"));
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
    let sessions = BrowserSessions::new(dir.path().join("browser"));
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
