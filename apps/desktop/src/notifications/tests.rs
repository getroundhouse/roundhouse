use protocol::client::chat_lists::{ChatNeed, ChatNeeds};
use protocol::model::{ChatId, Rev};

use super::{Changes, Watch, Why};

fn needs(through: u64, chats: impl IntoIterator<Item = (ChatId, ChatNeed)>) -> ChatNeeds {
    ChatNeeds { through: Rev::new(through), chats: chats.into_iter().collect() }
}

fn reply(id: &str, revision: u64) -> (ChatId, ChatNeed) {
    (
        id.into(),
        ChatNeed {
            workspace: "w".into(),
            title: None,
            unread_since: Some(Rev::new(revision)),
            waiting_since: None,
            stopped_since: None,
            workspace_label: "alder".into(),
        },
    )
}

fn came(changes: &Changes) -> Vec<(&str, Why)> {
    changes.came.iter().map(|came| (came.chat.as_str(), came.why)).collect()
}

#[test]
fn first_look_is_quiet_and_dismisses_a_previous_runs_banner_once_read() {
    let mut watch = Watch::default();
    let id = "a".into();
    assert_eq!(watch.look(&needs(5, [reply("a", 4)]), None), Changes::default());
    assert_eq!(watch.look(&needs(6, []), None).went, [id]);
    assert_eq!(watch.look(&needs(6, []), None), Changes::default());
}

#[test]
fn a_turn_entirely_inside_a_gap_can_replace_another_unread_chat_at_the_same_count() {
    let mut watch = Watch::default();
    watch.look(&needs(10, [reply("a", 7)]), None);
    let now = needs(17, [reply("b", 15)]);
    let changes = watch.look(&now, None);
    assert_eq!(changes.went, [ChatId::from("a")]);
    assert_eq!(came(&changes), [("b", Why::Finished)]);
    assert_eq!(changes.came[0].workspace_label, "alder");
    assert_eq!(watch.look(&now, None), Changes::default());
    assert_eq!(came(&watch.look(&needs(21, [reply("b", 20)]), None)), [("b", Why::Finished)]);
}

#[test]
fn reading_suppresses_a_new_wait_and_takes_back_an_existing_banner_once() {
    let mut watch = Watch::default();
    let id = ChatId::from("a");
    watch.look(&needs(1, []), None);
    let now = needs(3, [(id.clone(), ChatNeed { waiting_since: Some(Rev::new(3)), ..reply("a", 2).1 })]);
    assert_eq!(watch.look(&now, Some(&id)), Changes::default());
    assert_eq!(watch.look(&now, None), Changes::default());
    let again = needs(5, [(id.clone(), ChatNeed { waiting_since: Some(Rev::new(5)), ..reply("a", 4).1 })]);
    assert_eq!(came(&watch.look(&again, None)), [("a", Why::WaitingOnYou)]);
    assert_eq!(watch.look(&again, Some(&id)).went, std::slice::from_ref(&id));
    assert_eq!(watch.look(&again, Some(&id)), Changes::default());
    assert_eq!(watch.look(&again, None), Changes::default());
}

#[test]
fn repeated_failure_wins_over_its_reply_and_older_reasons_stay_quiet() {
    let mut watch = Watch::default();
    watch.look(&needs(1, []), None);
    for through in [3, 9] {
        let mut failed = reply("a", through);
        failed.1.stopped_since = Some(Rev::new(through));
        assert_eq!(came(&watch.look(&needs(through, [failed]), None)), [("a", Why::StoppedShort)]);
    }
    assert_eq!(watch.look(&needs(10, [reply("a", 9)]), None), Changes::default());
    assert_eq!(watch.look(&needs(11, []), None).went, [ChatId::from("a")]);
}

#[test]
fn a_restored_database_establishes_a_quiet_baseline() {
    let mut watch = Watch::default();
    watch.look(&needs(23, []), None);
    assert_eq!(watch.look(&needs(7, [reply("a", 6)]), None), Changes::default());
    assert_eq!(came(&watch.look(&needs(9, [reply("a", 8)]), None)), [("a", Why::Finished)]);
}
