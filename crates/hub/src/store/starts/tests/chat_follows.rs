use std::path::Path;

use protocol::fixtures::start_follow;
use protocol::model::{FollowEnd, FollowEnded, FollowOf};
use protocol::worker::reads::follow_prompt;
use serde_json::Value;

use super::super::PendingStart;
use super::started::{archive, chat, key, lisbon, lisbon_id, start, unfollow, with_its_chat, with_its_prompt_sent};
use crate::store::tests::{open_in, store_with_session};
use crate::store::{Store, WorkspacePlacement};

fn requested(dir: &Path) -> Store {
    let store = store_with_session(dir);
    let start = PendingStart { follow_chat: true, ..start() };
    let placement = WorkspacePlacement::local_checkout("/repo");
    store.record_start(&lisbon(), &placement, &start, &start_follow("f", "w-lisbon"), &key("k")).unwrap().unwrap();
    store
}

fn news(store: &Store) -> Vec<Value> {
    store.news_in("s").iter().filter_map(|news| follow_prompt(&news.from)).collect()
}

#[test]
fn stopping_the_chat_before_it_has_the_prompt_ends_only_startup_and_archiving_ends_the_chat_follow() {
    let dir = tempfile::tempdir().unwrap();
    drop(requested(dir.path()));
    let store = open_in(dir.path());
    with_its_chat(&store);
    assert_eq!(store.get_session(&"s".into()).unwrap().session.follows.len(), 2);
    drop(store);

    let store = open_in(dir.path());
    assert!(store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap().0);
    store.stops("s-lisbon");
    let notices = news(&store);
    assert_eq!(notices.len(), 1);
    let startup = &notices[0];
    assert_eq!(startup["follow_id"], "f");
    assert_eq!(startup["follow_ended"], true);
    assert_eq!(startup["happened"], "prompt_dropped");
    assert_eq!(startup["why"], "not_taken");
    let open = store.get_session(&"s".into()).unwrap().session.follows;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].of, FollowOf::Chat { session: chat() });
    assert_eq!(startup["chat_follow_id"], open[0].id.as_str());
    assert_ne!(open[0].id.as_str(), "f");

    archive(&store);
    let notices = news(&store);
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[1]["follow_id"], startup["chat_follow_id"]);
    assert_eq!(notices[1]["follow_ended"], true);
    assert_eq!(notices[1]["happened"], "workspace_archived");
    assert!(store.get_session(&"s".into()).unwrap().session.follows.is_empty());
}

#[test]
fn stopping_startup_reporting_before_creation_doesnt_cancel_the_chat_follow() {
    let dir = tempfile::tempdir().unwrap();
    let store = requested(dir.path());
    unfollow(&store);
    with_its_prompt_sent(&store);
    let open = store.get_session(&"s".into()).unwrap().session.follows;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].of, FollowOf::Chat { session: chat() });
    let ended = FollowEnded { at_ms: 6, how: FollowEnd::CalledOffByPerson };
    store.end_follow(&"s".into(), &open[0].id, ended).unwrap();
    archive(&store);

    let notices = news(&store);
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0]["follow_id"], "f");
    assert_eq!(notices[1]["follow_id"], open[0].id.as_str());
    assert_eq!(notices[1]["chat"], "roundhouse://chat/s-lisbon");
    for notice in notices {
        assert_eq!(notice["happened"], "stopped_by_person");
        assert!(notice.get("instruction").is_none());
        assert_eq!(notice["follow_ended"], true);
    }
}
