use protocol::client::chat_lists::{ChatList, ChatRow, Work};
use protocol::client::chats::ChatMeta;
use protocol::fixtures::{chat_meta, chat_row, workspace_row};
use protocol::model::{Seq, SetupStatus, WorkspaceStatus};

use super::{Alerts, Mark, Reading, needs_notification_badge, workspace_marking};

fn chat(id: &str, reply: u64, read: u64, active_ms: i64) -> ChatRow {
    ChatRow { reply_seq: Seq::new(reply), read_seq: Seq::new(read), last_active_at_ms: active_ms, ..chat_row(id) }
}

fn shown(reply: u64, read: u64) -> ChatMeta {
    let mut detail = chat_meta("a");
    detail.reading.reply_seq = Seq::new(reply);
    detail.reading.read_seq = Seq::new(read);
    detail
}

fn ids(chats: &[ChatRow]) -> Vec<&str> {
    chats.iter().map(|chat| chat.id.as_str()).collect()
}

#[test]
fn a_workspace_with_unread_replies_marks_each_of_those_chats_read() {
    let chats = [chat("a", 4, 4, 30), chat("b", 6, 2, 10), chat("c", 3, 1, 20)];
    let (mark, marked) = workspace_marking(&chats, ChatRow::unread).unwrap();
    assert_eq!((mark, ids(&marked)), (Mark::Read, vec!["b", "c"]));
}

#[test]
fn a_workspace_with_everything_read_marks_the_last_worked_in_reply_unread() {
    let chats = [chat("a", 4, 4, 30), chat("b", 6, 6, 50), chat("c", 0, 0, 90)];
    let (mark, marked) = workspace_marking(&chats, ChatRow::unread).unwrap();
    assert_eq!((mark, ids(&marked)), (Mark::Unread, vec!["b"]), "c has no reply");
}

#[test]
fn closed_chats_and_a_workspace_with_no_reply_are_left_alone() {
    let mut closed = chat("a", 6, 2, 10);
    closed.closed_at_ms = Some(20);
    assert_eq!(workspace_marking(&[closed, chat("b", 0, 0, 30)], ChatRow::unread), None);
}

#[test]
fn what_the_client_shows_as_read_is_read() {
    let chats = [chat("a", 6, 2, 10)];
    let (mark, _) = workspace_marking(&chats, |_| false).unwrap();
    assert_eq!(mark, Mark::Unread, "a reply being marked read shows as read already");
}

#[test]
fn a_chat_shown_with_an_unread_reply_is_read_once_and_again_for_each_reply_after() {
    let mut reading = Reading::default();
    assert!(reading.read(Some(&shown(4, 2))), "shown with a reply nobody has read");
    assert!(!reading.read(Some(&shown(4, 2))), "the same reply, before the hub says it's read");
    assert!(reading.read(Some(&shown(6, 4))), "a reply that came while it showed");
}

#[test]
fn a_chat_marked_unread_while_it_shows_stays_unread_until_its_shown_again() {
    let mut reading = Reading::default();
    assert!(reading.read(Some(&shown(4, 2))));
    assert!(!reading.read(Some(&shown(4, 3))), "marked unread again, still showing");
    assert!(!reading.read(None), "gone elsewhere");
    assert!(reading.read(Some(&shown(4, 3))), "shown again");
}

#[test]
fn without_a_hub_a_chat_no_longer_in_front_is_read_again_once_it_is() {
    let mut reading = Reading::default();
    let a = shown(4, 2);
    assert!(reading.read(Some(&a)));
    reading.forget_unless(Some(&a.id));
    assert!(!reading.read(Some(&a)), "still in front");
    reading.forget_unless(None);
    assert!(reading.read(Some(&a)), "gone and back");
}

#[test]
fn a_chat_can_have_several_questions_while_working_and_still_need_no_approval() {
    let working = ChatRow { work: Work::Working, open_questions: 2, ..chat_row("working") };
    let waiting = ChatRow { waiting: true, open_questions: 1, ..chat("waiting", 3, 1, 0) };
    let failed = ChatRow { work: Work::Failed, ..chat("failed", 4, 1, 0) };
    let closed = ChatRow { id: "closed".into(), closed_at_ms: Some(1), ..waiting.clone() };
    let list = ChatList { workspace_id: "w".into(), chats: vec![working, waiting, failed, closed] };

    let alerts: Vec<_> = list.chats.iter().map(Alerts::chat).collect();

    assert_eq!(alerts[0], Alerts { open_questions: 2, ..Alerts::default() });
    assert!(!alerts[0].needs_a_look());
    assert_eq!(alerts[1], Alerts { unread: 1, waiting_for_approval: 1, open_questions: 1, ..Alerts::default() });
    assert!(alerts[1].after_read().needs_a_look(), "reading answers nothing");
    assert_eq!(alerts[2], Alerts { unread: 1, stopped_short: 1, ..Alerts::default() });
    assert_eq!(alerts[3], Alerts::default(), "a closed chat doesn't count");
}

#[test]
fn a_pending_read_leaves_the_second_unread_chat_visible_and_archive_only_hides_unread() {
    let mut workspace = workspace_row("w");
    workspace.activity.unread = 1;
    assert!(Alerts::workspace(&workspace).needs_a_look());
    assert!(!Alerts::workspace(&workspace).after_read().needs_a_look(), "shown as read by the client");
    workspace.activity.unread = 2;
    assert!(Alerts::workspace(&workspace).after_read().needs_a_look(), "another chat still has an unread reply");
    workspace.status = WorkspaceStatus::Archived;
    assert!(!Alerts::workspace(&workspace).needs_a_look(), "archived, until it's back");
    workspace.activity.waiting_for_approval = 1;
    assert!(Alerts::workspace(&workspace).needs_a_look(), "waiting on the person, wherever it is");
}

#[test]
fn a_stopped_chat_counts_for_the_badge_without_brightening_the_title() {
    let mut row = workspace_row("w");
    row.activity.working = 1;
    row.activity.open_questions = 2;
    row.setup = SetupStatus::Failed { code: Some(1) };
    assert_eq!(Alerts::workspace(&row), Alerts { setup_failed: true, open_questions: 2, ..Alerts::default() });
    assert!(!Alerts::workspace(&row).needs_a_look());
    assert!(!needs_notification_badge(&row));

    row.activity.stopped_short = 1;
    assert!(!Alerts::workspace(&row).needs_a_look());
    assert!(needs_notification_badge(&row));
    row.activity.stopped_short = 0;
    row.activity.waiting_for_approval = 1;
    assert!(Alerts::workspace(&row).needs_a_look());
    assert!(needs_notification_badge(&row));
    row.activity.waiting_for_approval = 0;
    row.activity.unread = 1;
    assert!(needs_notification_badge(&row));
}

#[test]
fn only_listed_workspaces_count_for_the_badge() {
    use WorkspaceStatus::{Archived, Archiving, Creating, Ready, Restoring, Unknown};
    let mut row = workspace_row("w");
    row.activity.unread = 2;
    row.activity.waiting_for_approval = 3;
    row.activity.stopped_short = 1;
    row.activity.open_questions = 4;
    row.setup = SetupStatus::Failed { code: None };

    assert_eq!(
        Alerts::workspace(&row),
        Alerts { unread: 2, waiting_for_approval: 3, stopped_short: 1, open_questions: 4, setup_failed: true }
    );
    for status in [Ready, Archiving, Archived, Restoring, Creating, Unknown] {
        row.status = status;
        assert_eq!(needs_notification_badge(&row), matches!(status, Ready | Archiving), "{status:?}");
    }
}
