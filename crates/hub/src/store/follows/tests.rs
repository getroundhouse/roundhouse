use protocol::fixtures::{pull_requests_of, pull_requests_of_mut};
use protocol::model::{FollowOf, FollowUntil, PullRequestFollow, PullRequestNumber, ToldBy};

use super::*;
use crate::store::columns::OneValue;
use crate::store::tests::{idle_session, store_with_session};
use crate::store::{Ended, Move, Told, ToldProblem};

fn archive(store: &Store) -> protocol::model::Workspace {
    store.start_move(&"w".into(), Move::Archive).unwrap().expect("it was ready");
    store.end_move(&"w".into(), Move::Archive, Ended::Done).unwrap().0
}

fn follow(id: &str) -> Follow {
    Follow {
        id: id.into(),
        session_id: "s".into(),
        workspace_id: "w".into(),
        call: Some(format!("toolu_{id}").into()),
        started_at_ms: 1,
        ended: None,
        told_by: ToldBy::Task,
        of: FollowOf::PullRequests(PullRequestFollow { number: 7, until: FollowUntil::Checks, watch: None }),
    }
}

pub(super) fn store_with_two_chats(dir: &std::path::Path) -> Store {
    let store = store_with_session(dir);
    let mut other = idle_session(1);
    other.session.id = "t".into();
    store.insert_session(&other, None).unwrap();
    store
}

fn how(store: &Store, id: &str) -> Option<FollowEnded> {
    store.follow(&id.into()).unwrap().ended
}

#[test]
fn a_follow_is_kept_as_it_was_asked_for_and_ends_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let asked = follow("a");
    store.start_follow(&asked).unwrap();

    assert_eq!(store.follow(&"a".into()).unwrap(), asked);
    assert_eq!(store.workspaces_with_follows().unwrap(), HashSet::from(["w".into()]));

    let merged = FollowEnded { at_ms: 7, how: FollowEnd::Merged };
    let ended = store.end_follow(&"a".into(), merged).unwrap();
    assert_eq!(ended, Some(Follow { ended: Some(merged), ..asked }));
    let again = store.end_follow(&"a".into(), FollowEnded { at_ms: 8, how: FollowEnd::Cancelled }).unwrap();
    assert_eq!(again, None, "it ended once");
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
fn independent_follows_coexist_and_retries_reuse_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = store.start_follow(&follow("a")).unwrap();
    let second = store.start_follow(&Follow { started_at_ms: 5, ..follow("b") }).unwrap();
    let retried = store.start_follow(&Follow { id: "retry".into(), ..first.clone() }).unwrap();

    assert_eq!(retried, first);
    let session = store.get_session(&"s".into()).unwrap().session;
    assert_eq!(session.follows, [first, second]);
    assert_eq!(how(&store, "a"), None);
    assert_eq!(how(&store, "b"), None);
}

#[test]
fn closing_a_chat_or_archiving_its_workspace_ends_its_follows() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    store.start_follow(&follow("a")).unwrap();
    store.start_follow(&Follow { session_id: "t".into(), ..follow("b") }).unwrap();

    store.set_session_closed(&"s".into(), Some(3)).unwrap();
    let after_closing = (how(&store, "a"), how(&store, "b"));
    let archived = archive(&store);

    let cancelled = |at_ms| Some(FollowEnded { at_ms, how: FollowEnd::Cancelled });
    assert_eq!(after_closing, (cancelled(3), None), "only the closed chat's");
    assert_eq!(how(&store, "b"), cancelled(archived.archived_at_ms.unwrap()));
    assert!(store.workspaces_with_follows().unwrap().is_empty());
}

/// A workspace's follows are called off as it starts being archived, before the archive script runs.
#[test]
fn a_workspaces_follows_are_called_off_together_and_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    store.start_follow(&follow("a")).unwrap();
    store.start_follow(&Follow { session_id: "t".into(), ..follow("b") }).unwrap();

    let elsewhere = store.call_off_workspace_follows(&"v".into(), 2).unwrap();
    let mut called_off = store.call_off_workspace_follows(&"w".into(), 3).unwrap();
    called_off.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));

    assert!(elsewhere.is_empty());
    let ids: Vec<_> = called_off.into_iter().map(|follow| follow.id).collect();
    assert_eq!(ids, [FollowId::from("a"), FollowId::from("b")]);
    let cancelled = Some(FollowEnded { at_ms: 3, how: FollowEnd::Cancelled });
    assert_eq!((how(&store, "a"), how(&store, "b")), (cancelled, cancelled));
}

/// One that has ended isn't, nor is another chat's, and a call off sent again after the agent has started another
/// follow doesn't end that one.
#[test]
fn a_chats_open_follow_is_called_off_by_its_id_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    store.start_follow(&follow("a")).unwrap();
    store.end_follow(&"a".into(), FollowEnded { at_ms: 2, how: FollowEnd::Merged }).unwrap();
    store.start_follow(&Follow { call: Some("toolu_2".into()), ..follow("b") }).unwrap();
    store.start_follow(&Follow { session_id: "t".into(), ..follow("c") }).unwrap();
    let call_off = |follow: &str, at_ms| {
        let called_off = store.call_off_session_follow(&"s".into(), &follow.into(), at_ms).unwrap();
        called_off.map(|follow| follow.id)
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

#[test]
fn a_follow_doesnt_start_in_a_closed_chat_or_an_archived_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_two_chats(dir.path());
    store.set_session_closed(&"s".into(), Some(3)).unwrap();
    let in_a_closed_chat = store.start_follow(&follow("a"));
    store.start_move(&"w".into(), Move::Archive).unwrap();
    let as_it_is_archived = store.start_follow(&Follow { session_id: "t".into(), ..follow("b") });
    store.end_move(&"w".into(), Move::Archive, Ended::Done).unwrap();
    let in_an_archived_workspace = store.start_follow(&Follow { session_id: "t".into(), ..follow("b") });

    assert!(matches!(in_a_closed_chat, Err(StoreError::NotFound { .. })), "{in_a_closed_chat:?}");
    assert!(matches!(as_it_is_archived, Err(StoreError::NotFound { .. })), "{as_it_is_archived:?}");
    assert!(matches!(in_an_archived_workspace, Err(StoreError::NotFound { .. })), "{in_an_archived_workspace:?}");
    assert!(store.workspaces_with_follows().unwrap().is_empty());
}

#[test]
fn a_follow_nobody_asked_for_isnt_there() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    assert!(matches!(store.follow(&"nothing".into()), Err(StoreError::NotFound { kind: "wait", .. })));
}

#[test]
fn a_follow_is_found_by_the_call_that_started_it_whether_or_not_it_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.start_follow(&follow("a")).unwrap();
    store.start_follow(&Follow { call: Some("toolu_2".into()), started_at_ms: 5, ..follow("b") }).unwrap();

    let first = store.follow_of_call(&"s".into(), &"toolu_a".into()).unwrap();
    let none = store.follow_of_call(&"s".into(), &"toolu_3".into()).unwrap();

    assert_eq!(first.map(|follow| (follow.id, follow.ended.map(|ended| ended.how))), Some(("a".into(), None)));
    assert_eq!(none, None);
}

/// However the follow ends: by the agent, or as its workspace is archived.
#[test]
fn a_chats_record_shows_its_open_follow_and_moves_as_one_starts_or_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let read = || store.get_session(&"s".into()).unwrap().session;
    let mut revs = vec![read().rev];
    let mut moved = |shown: Option<&str>| {
        let session = read();
        assert_eq!(session.follows.first().map(|follow| follow.id.to_string()).as_deref(), shown);
        assert!(session.rev > *revs.last().unwrap(), "the revision moved, to show {shown:?}");
        revs.push(session.rev);
    };

    store.start_follow(&follow("a")).unwrap();
    moved(Some("a"));
    store.end_follow(&"a".into(), FollowEnded { at_ms: 2, how: FollowEnd::Cancelled }).unwrap();
    moved(None);
    store.start_follow(&follow("b")).unwrap();
    moved(Some("b"));
    store.start_follow(&follow("c")).unwrap();
    moved(Some("b"));
    store.end_follow(&"b".into(), FollowEnded { at_ms: 3, how: FollowEnd::Cancelled }).unwrap();
    moved(Some("c"));
    store.end_follow(&"c".into(), FollowEnded { at_ms: 3, how: FollowEnd::Cancelled }).unwrap();
    moved(None);
    store.start_follow(&follow("d")).unwrap();
    store.call_off_workspace_follows(&"w".into(), 4).unwrap();
    moved(None);

    assert_eq!(read().follows, []);
    let shown = follow("e");
    store.start_follow(&shown).unwrap();
    assert_eq!(read().follows, [shown], "as it was asked for");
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
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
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
    let rev = |id: &str| store.get_session(&id.into()).unwrap().session.rev;
    assert!(rev("s") > rev("t"), "its chat's revision moved");
    let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    let left: Option<String> = conn.query_row("SELECT watch FROM follows WHERE id = 'b'", [], OneValue::read).unwrap();
    assert_eq!(left.as_deref(), Some("not a watch"));
}

/// Its chat's revision moves too, and one that had ended keeps how it ended.
#[test]
fn an_open_wait_the_singular_tool_started_is_called_off_once_as_the_database_migrates() {
    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
    let chat = |id: &str| {
        format!(
            "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
                 VALUES ('{id}', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);"
        )
    };
    let waits =
        "INSERT INTO waits (id, session_id, workspace_id, number, call, until, started_at_ms, ended_at_ms, ended)
        VALUES ('open', 's', 'w', 7, 'toolu_1', 'checks', 1, NULL, NULL),
            ('ended', 's', 'w', 7, 'toolu_2', 'done', 1, 2, 'merged');";
    // The chat `t` is made after the waits, so its revision is newer than `s`'s until `s`'s moves.
    let rows = format!("{}{waits}{}", chat("s"), chat("t"));

    let store = crate::store::older::store_from_before(dir.path(), crate::store::schema::AT_THE_FLOOR, &rows);

    let read = |id: &str| store.get_session(&id.into()).unwrap().session;
    assert_eq!(read("s").follows, [], "no follow is open");
    assert!(read("s").rev > read("t").rev, "its chat's revision moved");
    assert_eq!(how(&store, "open").map(|ended| ended.how), Some(FollowEnd::Cancelled));
    assert_eq!(how(&store, "ended"), Some(FollowEnded { at_ms: 2, how: FollowEnd::Merged }));
}

/// Open and ended, and one that ended with no watch, as one the singular tool started did. Nothing is left by the old
/// names, and closing the chat ends the open one, by the trigger made again.
#[test]
fn waits_from_before_follows_are_kept_as_follows_under_their_ids() {
    let dir = tempfile::tempdir().unwrap();
    let watch = pull_requests_of(&protocol::fixtures::pull_request_wait("a")).watch.clone().unwrap().recorded();
    let (kept, mode) =
        (serde_json::to_string(&watch).unwrap(), serde_json::to_string(&idle_session(1).session.mode).unwrap());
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
    let listed = store.get_session(&"s".into()).unwrap().session.follows;
    let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    let named = |like: &str| -> Vec<String> {
        let mut query =
            conn.prepare("SELECT name FROM sqlite_master WHERE name LIKE ?1 OR sql LIKE ?1 ORDER BY name").unwrap();
        query.query_map([like], OneValue::read::<String>).unwrap().collect::<Result<_, _>>().unwrap()
    };
    store.set_session_closed(&"s".into(), Some(9)).unwrap();

    let watched = |id: &str| {
        let mut follow = follow(id);
        pull_requests_of_mut(&mut follow).watch = Some(Box::new(watch.clone()));
        follow
    };
    let open = watched("open");
    let ended = Follow { ended: Some(FollowEnded { at_ms: 3, how: FollowEnd::ChecksPassed }), ..watched("ended") };
    let mut unwatched =
        Follow { call: None, ended: Some(FollowEnded { at_ms: 2, how: FollowEnd::Merged }), ..follow("unwatched") };
    pull_requests_of_mut(&mut unwatched).until = FollowUntil::Done;
    assert_eq!(migrated, [open.clone(), ended, unwatched]);
    assert_eq!(listed, [open], "only the open one");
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
    assert_eq!(how(&store, "open"), Some(FollowEnded { at_ms: 9, how: FollowEnd::Cancelled }));
    assert_eq!(how(&store, "ended").map(|ended| ended.how), Some(FollowEnd::ChecksPassed), "as it ended");
}

/// As every one kept before follows were told any other way was, having told nothing. One told through the queue reads
/// back so, in its record and in its chat's, which the store reads apart, and keeps what it has told beside it.
#[test]
fn a_follow_kept_before_the_queue_told_any_is_told_by_its_task_and_one_told_through_the_queue_keeps_what_it_told() {
    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
    let rows = format!(
        "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
             VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);
         INSERT INTO follows (id, session_id, workspace_id, number, call, until, started_at_ms)
             VALUES ('kept', 's', 'w', 7, 'toolu_kept', 'checks', 1);"
    );
    let before = crate::store::schema::BEFORE_TOLD_THROUGH_THE_QUEUE;
    let store = crate::store::older::store_from_before(dir.path(), before, &rows);
    let queued = Follow { told_by: ToldBy::Queue, started_at_ms: 2, ..follow("told") };
    let mut told = Told::default();
    told.of_mut(PullRequestNumber::try_from(7).unwrap()).keep(ToldProblem::Draft);

    store.follow_asked(&queued, &"k".into(), |_, kept| *kept = told.clone()).unwrap();

    assert_eq!(store.follow(&"kept".into()).unwrap(), follow("kept"));
    assert_eq!(store.follow(&"told".into()).unwrap(), queued);
    assert_eq!(store.get_session(&"s".into()).unwrap().session.follows, [follow("kept"), queued]);
    let conn = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    let kept = |id: &str| -> Told {
        let json: String = conn.query_row("SELECT told FROM follows WHERE id = ?", [id], OneValue::read).unwrap();
        serde_json::from_str(&json).unwrap()
    };
    assert_eq!((kept("kept"), kept("told")), (Told::default(), told));
}
