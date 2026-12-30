use std::collections::HashSet;

use protocol::fixtures::{pull_requests_of, pull_requests_of_mut};
use protocol::model::{FollowOf, FollowUntil, PullRequestFollow, ToldBy};

use super::*;
use crate::lifecycle::{Evidence, Input, Work};
use crate::scheduling::{Refusal, Timing};
use crate::store::columns::OneValue;
use crate::store::tests::{new_chat, store_with_chat};

fn follow(id: &str) -> Follow {
    Follow {
        id: id.into(),
        chat_id: "s".into(),
        workspace_id: "w".into(),
        call: Some(format!("toolu_{id}").into()),
        started_at_ms: 1,
        ended: None,
        told_by: ToldBy::Prompt,
        of: FollowOf::PullRequests(PullRequestFollow { number: 7, until: FollowUntil::Checks, watch: None }),
    }
}

pub(super) fn store_with_two_chats(dir: &std::path::Path) -> Store {
    let store = store_with_chat(dir);
    let other = new_chat("t", "w");
    store.create_chat(&other, crate::store::Creation::Seed).unwrap().unwrap();
    store
}

fn how(store: &Store, id: &str) -> Option<FollowEnded> {
    store.follow(&id.into()).unwrap().ended
}

#[test]
fn a_follow_is_kept_as_it_was_asked_for_and_ends_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let asked = follow("a");
    let woken = store.watches("s");
    store.start_follow(&asked).unwrap();
    woken();

    assert_eq!(store.follow(&"a".into()).unwrap(), asked);
    assert_eq!(store.workspaces_with_follows().unwrap(), HashSet::from(["w".into()]));

    let merged = FollowEnded { at_ms: 7, how: FollowEnd::Merged };
    let woken = store.watches("s");
    let ended = store.end_follow(&"s".into(), &"a".into(), merged).unwrap();
    store.judged(&ended);
    woken();
    assert_eq!(ended.changed, [Follow { ended: Some(merged), ..asked }]);
    let again =
        store.end_follow(&"s".into(), &"a".into(), FollowEnded { at_ms: 8, how: FollowEnd::Cancelled }).unwrap();
    assert!(again.changed.is_empty(), "it ended once");
    assert_eq!(how(&store, "a"), Some(merged));
    assert!(store.workspaces_with_follows().unwrap().is_empty());
    store.start_follow(&protocol::fixtures::pull_request_wait("b")).unwrap();
    assert_eq!(
        store.workspaces_with_follows().unwrap(),
        HashSet::from(["w".into()]),
        "one on explicit pull requests too"
    );
}

#[test]
fn a_chat_shows_each_of_its_open_follows() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let first = store.start_follow(&follow("a")).unwrap();
    let second = store.start_follow(&Follow { started_at_ms: 5, ..follow("b") }).unwrap();

    assert_eq!(store.open_follows(&"s".into()).unwrap(), [first, second]);
}

/// Its agent hears of none, since that would start it again.
#[test]
fn stopping_or_closing_a_chat_or_archiving_its_workspace_ends_its_follows_and_no_others() {
    type End = (&'static str, fn(&Store) -> Judged, &'static [&'static str]);
    let ends: [End; 3] = [
        ("stopped", |store| store.stops("s").told, &["a"]),
        ("closed", |store| store.closes("s", true).told, &["a"]),
        ("archived", |store| store.archives("w"), &["a", "b"]),
    ];
    for (why, end, ended) in ends {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_two_chats(dir.path());
        store.start_follow(&follow("a")).unwrap();
        store.start_follow(&Follow { chat_id: "t".into(), ..follow("b") }).unwrap();

        let told = end(&store);

        for id in ["a", "b"] {
            let how = how(&store, id).map(|ended| ended.how);
            assert_eq!(how, ended.contains(&id).then_some(FollowEnd::Cancelled), "{why}: {id}");
        }
        let mut changed: Vec<_> = told.changed.iter().map(|follow| follow.id.as_str()).collect();
        changed.sort_unstable();
        assert_eq!(changed, ended, "{why}");
        assert!(store.news_in("s").is_empty() && store.news_in("t").is_empty(), "{why}");
    }
}

#[test]
fn archiving_asks_first_while_a_chat_follows_something() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let at_risk = || store.work_at_risk(&"w".into(), &HashSet::new()).unwrap();
    assert!(at_risk().is_empty());

    store.start_follow(&follow("a")).unwrap();
    assert_eq!(at_risk(), [("s".into(), Work::Follow)]);

    store.stops("s");
    assert!(at_risk().is_empty());
}

/// One that has ended isn't, nor is another chat's, and a call off sent again after the agent has started another
/// follow doesn't end that one.
#[test]
fn a_chats_open_follow_is_called_off_by_its_id_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    store.start_follow(&follow("a")).unwrap();
    store.end_follow(&"s".into(), &"a".into(), FollowEnded { at_ms: 2, how: FollowEnd::Merged }).unwrap();
    store.start_follow(&Follow { call: Some("toolu_2".into()), ..follow("b") }).unwrap();
    store.start_follow(&Follow { chat_id: "t".into(), ..follow("c") }).unwrap();
    let call_off = |follow: &str, at_ms| {
        let ended = FollowEnded { at_ms, how: FollowEnd::CalledOffByPerson };
        store.end_follow(&"s".into(), &follow.into(), ended).unwrap().changed.pop().map(|follow| follow.id)
    };

    let (ended, elsewhere, called_off) = (call_off("a", 3), call_off("c", 3), call_off("b", 3));
    store.start_follow(&Follow { call: Some("toolu_3".into()), ..follow("d") }).unwrap();
    let again = call_off("b", 4);

    assert_eq!([ended, elsewhere, called_off, again], [None, None, Some(FollowId::from("b")), None]);
    let ended = |at_ms, how| Some(FollowEnded { at_ms, how });
    assert_eq!(how(&store, "a"), ended(2, FollowEnd::Merged), "an ended one stays as it ended");
    assert_eq!(how(&store, "b"), ended(3, FollowEnd::CalledOffByPerson));
    assert_eq!(
        (how(&store, "c"), how(&store, "d")),
        (None, None),
        "another chat's follow, and the agent's next follow"
    );
}

/// An agent told to stop can still be asking as it goes.
#[test]
fn a_follow_doesnt_start_in_a_stopped_or_closed_chat_or_an_archived_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    let refused = |follow: &Follow| matches!(store.start_follow(follow), Err(StoreError::NotFound { .. }));
    let elsewhere = Follow { chat_id: "t".into(), ..follow("b") };

    store.stops("s");
    let stopped = store.start_follow(&follow("a"));
    assert!(matches!(stopped, Err(StoreError::Refused(Refusal::Stopping))), "{stopped:?}");
    store.sends("s", &hub_scheduling::testing::submission("again", Timing::Now));
    store.start_follow(&follow("a")).unwrap();

    store.closes("s", true);
    assert!(refused(&follow("c")), "closed");
    store.advance_workspace(&"w".into(), Input::Archive, None).unwrap().expect("it was ready");
    assert!(refused(&elsewhere), "being archived");
    store.advances(&"w".into(), Evidence::Blocked);
    store.archives("w");
    assert!(refused(&elsewhere), "archived");
    assert!(store.workspaces_with_follows().unwrap().is_empty());
}

#[test]
fn a_follow_nobody_asked_for_isnt_there() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());

    assert!(matches!(store.follow(&"nothing".into()), Err(StoreError::NotFound { kind: "wait", .. })));
}

#[test]
fn a_chats_record_shows_its_open_follow_and_moves_as_one_starts_or_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let read = || store.chat(&"s".into()).unwrap();
    let mut revs = vec![read().rev];
    let mut moved = |shown: Option<&str>| {
        let chat = read();
        assert_eq!(store.open_follows(&chat.id).unwrap().first().map(|follow| follow.id.to_string()).as_deref(), shown);
        assert!(chat.rev > *revs.last().unwrap(), "the revision moved, to show {shown:?}");
        revs.push(chat.rev);
    };

    store.start_follow(&follow("a")).unwrap();
    moved(Some("a"));
    store.end_follow(&"s".into(), &"a".into(), FollowEnded { at_ms: 2, how: FollowEnd::Cancelled }).unwrap();
    moved(None);
    store.start_follow(&follow("b")).unwrap();
    moved(Some("b"));
    store.start_follow(&follow("c")).unwrap();
    moved(Some("b"));
    store.end_follow(&"s".into(), &"b".into(), FollowEnded { at_ms: 3, how: FollowEnd::Cancelled }).unwrap();
    moved(Some("c"));
    store.end_follow(&"s".into(), &"c".into(), FollowEnded { at_ms: 3, how: FollowEnd::Cancelled }).unwrap();
    moved(None);
    let shown = follow("d");
    store.start_follow(&shown).unwrap();
    assert_eq!(store.open_follows(&"s".into()).unwrap(), [shown], "as it was asked for");
    moved(Some("d"));
    store.stops("s");
    moved(None);
}

/// What it asked for, what it saw as it started and its deadline stay, so the hub's next read finds the rest again. One
/// that's open moves its chat's revision. A watch that isn't one is left as it was.
#[test]
fn a_wait_from_before_facets_keeps_its_watch_but_the_pull_requests_it_saw() {
    let dir = tempfile::tempdir().unwrap();
    let mut watch =
        serde_json::to_value(pull_requests_of(&protocol::fixtures::pull_request_wait("a")).watch.clone().unwrap())
            .unwrap();
    watch["snapshot"]["pull_requests"] = serde_json::json!([{"pull_request": {"number": 7, "url": "u"}, "head": "h"}]);
    let mode = serde_json::to_string(&protocol::fixtures::full_access()).unwrap();
    let rows = format!(
        "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
             VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0),
                 ('t', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0),
                 ('u', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);
         INSERT INTO waits (id, session_id, workspace_id, number, call, until, started_at_ms, watch)
             VALUES ('a', 's', 'w', 7, NULL, 'checks', 1, '{watch}'),
                 ('b', 'u', 'w', 8, NULL, 'checks', 1, 'not a watch');"
    );

    let store = crate::store::older::store_from_before(dir.path(), crate::store::schema::BEFORE_WAITS_AS_FACETS, &rows);

    watch["snapshot"]["pull_requests"] = serde_json::json!([]);
    let expected: protocol::model::PullRequestWatch = serde_json::from_value(watch).unwrap();
    assert_eq!(pull_requests_of(&store.follow(&"a".into()).unwrap()).watch, Some(Box::new(expected)));
    let rev = |id: &str| store.chat(&id.into()).unwrap().rev;
    assert!(rev("s") > rev("t"), "its chat's revision moved");
    let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    let left: Option<String> = conn.query_row("SELECT watch FROM follows WHERE id = 'b'", [], OneValue::read).unwrap();
    assert_eq!(left.as_deref(), Some("not a watch"));
}

/// An open one was read again by the hub, so what it had read isn't kept. One that has ended keeps its last read.
#[test]
fn a_wait_that_ended_before_reads_were_observed_keeps_what_it_last_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut watch = pull_requests_of(&protocol::fixtures::pull_request_wait("a")).watch.clone().unwrap();
    watch.read_error = Some("offline".into());
    let (kept, mode) =
        (serde_json::to_string(&watch).unwrap(), serde_json::to_string(&protocol::fixtures::full_access()).unwrap());
    let rows = format!(
        "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
             VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);
         INSERT INTO waits (id, session_id, workspace_id, number, call, until, started_at_ms, watch, ended_at_ms, ended)
             VALUES ('open', 's', 'w', 7, NULL, 'required_checks', 1, '{kept}', NULL, NULL),
                 ('ended', 's', 'w', 7, NULL, 'required_checks', 1, '{kept}', 2, 'cancelled');"
    );

    let store =
        crate::store::older::store_from_before(dir.path(), crate::store::schema::BEFORE_WAIT_READ_OBSERVED, &rows);

    let of = |id: &str| pull_requests_of(&store.follow(&id.into()).unwrap()).watch.clone();
    assert_eq!([of("open"), of("ended")], [Some(Box::new(watch.recorded())), Some(watch)]);
}

/// Open and ended, and one that ended with no watch, as one the singular tool started did. Nothing is left by the old
/// names. The open one ends, since only an older worker could tell its agent of it.
#[test]
fn waits_from_before_follows_are_kept_as_follows_under_their_ids() {
    let dir = tempfile::tempdir().unwrap();
    let watch = pull_requests_of(&protocol::fixtures::pull_request_wait("a")).watch.clone().unwrap().recorded();
    let (kept, mode) =
        (serde_json::to_string(&watch).unwrap(), serde_json::to_string(&protocol::fixtures::full_access()).unwrap());
    let rows = format!(
        "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
             VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);
         INSERT INTO waits (id, session_id, workspace_id, number, call, until, started_at_ms, watch, ended_at_ms, ended)
             VALUES ('open', 's', 'w', 7, 'toolu_open', 'checks', 1, '{kept}', NULL, NULL),
                 ('ended', 's', 'w', 7, 'toolu_ended', 'checks', 1, '{kept}', 3, 'checks_passed'),
                 ('unwatched', 's', 'w', 7, NULL, 'done', 1, NULL, 2, 'merged');"
    );

    let store = crate::store::older::store_from_before(dir.path(), crate::store::schema::BEFORE_FOLLOWS, &rows);
    let migrated = ["open", "ended", "unwatched"].map(|id| store.follow(&id.into()).unwrap());
    let listed = store.open_follows(&"s".into()).unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    let named = |like: &str| -> Vec<String> {
        let mut query =
            conn.prepare("SELECT name FROM sqlite_master WHERE name LIKE ?1 OR sql LIKE ?1 ORDER BY name").unwrap();
        query.query_map([like], OneValue::read::<String>).unwrap().collect::<Result<_, _>>().unwrap()
    };

    let watched = |id: &str| {
        let mut follow = Follow { told_by: ToldBy::Task, ..follow(id) };
        pull_requests_of_mut(&mut follow).watch = Some(Box::new(watch.clone()));
        follow
    };
    let cancelled = migrated[0].ended;
    assert_eq!(cancelled.map(|ended| ended.how), Some(FollowEnd::Cancelled));
    let open = Follow { ended: cancelled, ..watched("open") };
    let ended = Follow { ended: Some(FollowEnded { at_ms: 3, how: FollowEnd::ChecksPassed }), ..watched("ended") };
    let mut unwatched =
        Follow { call: None, ended: Some(FollowEnded { at_ms: 2, how: FollowEnd::Merged }), ..follow("unwatched") };
    unwatched.told_by = ToldBy::Task;
    pull_requests_of_mut(&mut unwatched).until = FollowUntil::Done;
    assert_eq!(migrated, [open, ended, unwatched]);
    assert_eq!(listed, []);
    assert_eq!(named("%waits%"), Vec::<String>::new(), "nothing by the old names");
    let made_again = [
        "follows",
        "follows_by_ask",
        "follows_end_with_chat",
        "follows_end_with_workspace",
        "follows_followed",
        "follows_move_session_on_change",
        "follows_move_session_on_end",
        "follows_move_session_on_start",
        "follows_open",
        "follows_session",
        "follows_workspace",
    ];
    assert_eq!(named("follows%"), made_again);
}
