use std::collections::HashMap;

use protocol::fixtures::{pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowNews, PullRequestNumber, ToldBy};
use protocol::prompt::PromptFrom;

use crate::store::tests::store_with_session;

/// It's judged with what it's given, and its record and its chat's revision are left. One that ends keeps what it last
/// read, so a late read changes nothing of it, across reopening too.
#[test]
fn an_open_follows_record_keeps_none_of_what_it_read_and_one_that_ends_keeps_its_last_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let follow = pull_request_wait("a");
    store.start_follow(&follow).unwrap();
    let recorded = store.follow(&follow.id).unwrap();
    let before = store.get_session(&"s".into()).unwrap().session.rev;
    let read = pull_requests_of(&follow).watch.as_ref().unwrap().read();
    let reads = HashMap::from([(follow.id.clone(), read)]);

    let judged = store
        .revise_remote_follows(None, &reads, |follow, _| {
            let watch = pull_requests_of_mut(follow).watch.as_mut().unwrap();
            watch.last_attempt_at_ms = 9;
            watch.read_error = Some("offline".into());
            Vec::new()
        })
        .unwrap();

    assert!(judged.chats.is_empty(), "nothing told");
    let watch = pull_requests_of(&judged.changed[0]).watch.as_ref().unwrap();
    assert_eq!((watch.read_error.as_deref(), watch.snapshot.pull_requests.len()), (Some("offline"), 1));
    assert_eq!(pull_requests_of(&recorded).watch.as_ref().unwrap().snapshot.pull_requests, [], "none of the read");
    assert_eq!(store.follow(&follow.id).unwrap(), recorded, "nothing of the record changed");
    assert_eq!(store.get_session(&"s".into()).unwrap().session.rev, before);
    let ended = store
        .revise_remote_follows(None, &reads, |follow, _| {
            follow.ended = Some(FollowEnded { at_ms: 10, how: FollowEnd::Merged });
            Vec::new()
        })
        .unwrap();
    let frozen = store.follow(&follow.id).unwrap();
    assert_eq!(frozen, ended.changed[0]);
    assert_eq!(pull_requests_of(&frozen).watch, pull_requests_of(&follow).watch, "the last read, frozen");

    let changed = store
        .revise_remote_follows(None, &HashMap::new(), |follow, _| {
            pull_requests_of_mut(follow).watch.as_mut().unwrap().snapshot.observed_at_ms = 11;
            Vec::new()
        })
        .unwrap();

    assert!(changed.changed.is_empty());
    assert_eq!(store.follow(&follow.id).unwrap(), frozen);
    assert!(store.get_session(&"s".into()).unwrap().session.follows.is_empty());
    drop(store);
    let reopened = crate::store::tests::open_in(dir.path());
    assert_eq!(reopened.follow(&follow.id).unwrap(), frozen);
}

#[test]
fn deadlines_end_only_due_follows_and_leave_their_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut first = pull_request_wait("a");
    pull_requests_of_mut(&mut first).watch.as_mut().unwrap().deadline_at_ms = Some(10);
    store.start_follow(&first).unwrap();
    store.start_follow(&pull_request_wait("b")).unwrap();

    assert!(store.expire_remote_follows(9).unwrap().changed.is_empty());
    let ended = store.expire_remote_follows(10).unwrap();

    assert_eq!(ended.changed.len(), 1);
    assert!(ended.chats.is_empty(), "one told by its task tells nothing through the queue");
    assert_eq!(ended.changed[0].ended.unwrap().how, FollowEnd::TimedOut);
    // The hub keeps what it last read in the record once it has ended.
    assert_eq!(
        pull_requests_of(&ended.changed[0]).watch.as_deref(),
        Some(&pull_requests_of(&first).watch.as_ref().unwrap().recorded())
    );
    assert!(store.expire_remote_follows(11).unwrap().changed.is_empty());
    assert_eq!(store.remote_follows().unwrap()[0].id.as_str(), "b");
}

/// Its end and the news of it are kept in one commit, and only by what ended it, so neither is told twice.
#[test]
fn a_follow_told_through_the_queue_tells_its_deadline_once_with_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut follow = Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") };
    pull_requests_of_mut(&mut follow).watch.as_mut().unwrap().deadline_at_ms = Some(10);
    store.start_follow(&follow).unwrap();

    let ended = store.expire_remote_follows(10).unwrap();
    let again = store.expire_remote_follows(11).unwrap();

    let [chat] = &ended.chats[..] else { panic!("one chat told: {}", ended.chats.len()) };
    let ids: Vec<_> = chat.queued.iter().map(|queued| queued.client_msg_id.as_str()).collect();
    assert_eq!(ids, ["follow:a:1"]);
    let PromptFrom::Follow { news, .. } = &chat.queued[0].from else { panic!("news of a follow") };
    assert_eq!(news, &FollowNews::TimedOut { pull_requests: vec![PullRequestNumber::try_from(7).unwrap()] });
    assert_eq!(store.follow(&"a".into()).unwrap().ended.unwrap().how, FollowEnd::TimedOut);
    assert!(again.changed.is_empty() && again.chats.is_empty(), "told once");
    assert_eq!(store.get_session(&"s".into()).unwrap().session.queued.len(), 1);
}

#[test]
fn concurrent_retries_insert_one_follow_and_reuse_it_after_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let barrier = std::sync::Barrier::new(2);
    let follows = std::thread::scope(|scope| {
        let start = |id| {
            let mut follow = pull_request_wait(id);
            follow.call = Some("same".into());
            barrier.wait();
            store.start_follow(&follow).unwrap()
        };
        let a = scope.spawn(move || start("a"));
        let b = scope.spawn(move || start("b"));
        [a.join().unwrap(), b.join().unwrap()]
    });

    assert_eq!(follows[0], follows[1]);
    assert_eq!(store.remote_follows().unwrap().len(), 1);
    store.end_follow(&follows[0].id, FollowEnded { at_ms: 2, how: FollowEnd::Cancelled }).unwrap();
    let retry = store.start_follow(&follows[1]).unwrap();
    assert_eq!(retry.ended.unwrap().how, FollowEnd::Cancelled);
    assert!(store.remote_follows().unwrap().is_empty());
}
