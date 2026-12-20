use std::time::Duration;

use browser::{ContextId, TargetId};
use protocol::model::{SessionId, WorkspaceId};
use tokio::time::Instant;

use crate::browser_sessions::Closed;
use crate::browser_sessions::table::{AT_ONCE, Table, UNUSED_FOR};

fn context(name: &str) -> ContextId {
    ContextId(name.to_string())
}

fn target(name: &str) -> TargetId {
    TargetId(name.to_string())
}

fn workspace(number: usize) -> WorkspaceId {
    format!("w{number}").into()
}

/// A table with `count` sessions, `w0` opened first, each with a tab for chat `a`.
fn with_sessions(count: usize, at: Instant) -> Table {
    let mut table = Table::default();
    for number in 0..count {
        table.opened(workspace(number), context(&format!("c{number}")), at);
        table.tab_opened(
            &workspace(number),
            &context(&format!("c{number}")),
            &"a".into(),
            target(&format!("t{number}")),
        );
    }
    table
}

#[test]
fn each_chat_acts_on_its_own_tab_in_its_workspaces_session_until_it_switches_to_another() {
    let (now, w, (a, b)) = (Instant::now(), workspace(0), (SessionId::from("a"), SessionId::from("b")));
    let mut table = with_sessions(1, now);
    table.tab_opened(&w, &context("c0"), &b, target("t-b"));
    let mut replaced = with_sessions(1, now);

    table.switched(&w, &a, target("t-b"));
    replaced.tab_opened(&w, &context("a session before"), &b, target("t-late"));

    assert_eq!(table.used(&w, now), Some(context("c0")), "the same session as the workspace uses it again");
    assert_eq!(
        table.tabs_of(&w, &a),
        [target("t-b"), target("t0")],
        "the tab it switched to, then the one opened for it"
    );
    assert_eq!(table.tabs_of(&w, &b), [target("t-b")]);
    assert_eq!(table.tabs_of(&workspace(1), &a), Vec::<TargetId>::new());
    assert_eq!(replaced.tabs_of(&w, &b), Vec::<TargetId>::new(), "a tab opened in a session since replaced");
}

/// Eight sessions at once, and the one used longest ago closes for a ninth. *Unconfirmed:* eight.
#[test]
fn at_eight_sessions_another_closes_the_one_used_longest_ago_and_each_of_its_chats_is_told_once() {
    let now = Instant::now();
    let mut table = with_sessions(AT_ONCE - 1, now);
    let (w1, b) = (workspace(1), SessionId::from("b"));
    table.tab_opened(&w1, &context("c1"), &b, target("t-b"));
    let room_before = table.make_room();
    table.opened(workspace(AT_ONCE - 1), context("c-last"), now);
    table.used(&workspace(0), now);

    let closed = table.make_room();

    assert_eq!((room_before, AT_ONCE), (None, 8));
    assert_eq!(closed, Some(context("c1")), "w0 was opened first, and used again since");
    assert_eq!(table.used(&w1, now), None);
    let told = [table.told(&w1, &"a".into()), table.told(&w1, &b), table.told(&w1, &"c".into())];
    assert_eq!(told, [Some(Closed::AtTheLimit), Some(Closed::AtTheLimit), None], "c had no tab in it");
    assert_eq!(table.told(&w1, &"a".into()), None, "told once");
}

/// A session closes 30 minutes after it was last used. *Unconfirmed:* 30 minutes.
#[test]
fn a_session_unused_for_30_minutes_closes_and_one_used_meanwhile_stays_open() {
    let opened = Instant::now();
    let mut table = with_sessions(2, opened);
    table.used(&workspace(1), opened + Duration::from_mins(20));

    let early = table.close_unused(opened + UNUSED_FOR - Duration::from_millis(1));
    let closed = table.close_unused(opened + UNUSED_FOR);

    assert_eq!((early, closed), (Vec::new(), vec![context("c0")]));
    assert_eq!(UNUSED_FOR, Duration::from_mins(30));
    assert_eq!(table.next_unused_at(), Some(opened + Duration::from_mins(50)));
    assert_eq!(table.told(&workspace(0), &"a".into()), Some(Closed::Unused));
    assert_eq!(table.used(&workspace(1), opened + Duration::from_mins(40)), Some(context("c1")));
}

#[test]
fn as_the_browser_exits_every_session_closes_and_each_chat_with_a_tab_is_told() {
    let now = Instant::now();
    let mut table = with_sessions(2, now);
    table.switched(&workspace(1), &"b".into(), target("t1"));

    table.close_all(Closed::BrowserExited);

    assert!(table.is_empty());
    assert_eq!(table.next_unused_at(), None);
    let told = [table.told(&workspace(0), &"a".into()), table.told(&workspace(1), &"a".into())];
    assert_eq!(told, [Some(Closed::BrowserExited); 2]);
    assert_eq!(table.told(&workspace(1), &"b".into()), Some(Closed::BrowserExited), "it had switched to a tab there");
}

/// Archived, the workspace has no chat to tell.
#[test]
fn an_archived_workspaces_session_closes_and_nothing_of_it_is_kept() {
    let now = Instant::now();
    let mut table = with_sessions(2, now);
    table.close_unused(now + UNUSED_FOR);
    table.opened(workspace(0), context("c-again"), now + UNUSED_FOR);

    let archived = [table.archived(&workspace(0)), table.archived(&workspace(1))];

    assert_eq!(archived, [Some(context("c-again")), None]);
    assert!(table.is_empty());
    assert_eq!([table.told(&workspace(0), &"a".into()), table.told(&workspace(1), &"a".into())], [None, None]);
}
