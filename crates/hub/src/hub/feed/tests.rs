use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::client::HubNotice;
use protocol::model::{NewWorkspaceDraft, RecordKey, Rev, Session, Subagent};
use tokio::sync::broadcast;

use super::Feed;

const IDS: [&str; 3] = ["s", "t", "u"];

fn session(id: &str, rev: u64) -> Session {
    Session { rev: Rev::new(rev), ..protocol::fixtures::session(id) }
}

fn subagent(id: &str, call: &str, rev: u64) -> Subagent {
    Subagent { session_id: id.into(), rev: Rev::new(rev), ..protocol::fixtures::subagent(call) }
}

fn told(session: &Session) -> HubNotice {
    HubNotice::Session(session.clone())
}

fn heard(client: &mut broadcast::Receiver<std::sync::Arc<HubNotice>>) -> Vec<HubNotice> {
    std::iter::from_fn(|| client.try_recv().ok()).map(std::sync::Arc::unwrap_or_clone).collect()
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    /// A copy at 0, which is no record's revision, is newer than none.
    #[test]
    fn a_client_hears_each_copy_newer_than_the_last_of_its_record(sent in vec((0..IDS.len(), 0..8u64), 0..40)) {
        let feed = Feed::new();
        let mut client = feed.subscribe();

        for &(record, rev) in &sent {
            feed.send(told(&session(IDS[record], rev)));
        }

        let mut newest = [0; IDS.len()];
        let newer = sent.iter().filter(|&&(record, rev)| {
            let newer = rev > newest[record];
            newest[record] = newest[record].max(rev);
            newer
        });
        let expected: Vec<HubNotice> = newer.map(|&(record, rev)| told(&session(IDS[record], rev))).collect();
        prop_assert_eq!(heard(&mut client), expected);
    }
}

#[test]
fn a_copy_older_than_its_records_removal_isnt_told_of() {
    let feed = Feed::new();
    let mut client = feed.subscribe();
    let removed = HubNotice::Removed { record: RecordKey::Session { id: "s".into() }, rev: Rev::new(3) };

    feed.send(removed.clone());
    feed.send(told(&session("s", 2)));

    assert_eq!(heard(&mut client), [removed]);
}

#[test]
fn each_subagents_copies_are_in_order_apart_from_any_others() {
    let feed = Feed::new();
    let mut client = feed.subscribe();
    let copies = [subagent("s", "call-1", 2), subagent("t", "call-1", 2), subagent("s", "call-2", 2)];

    feed.send(told(&session("s", 2)));
    for copy in &copies {
        feed.send(HubNotice::Subagent(copy.clone()));
    }
    feed.send(HubNotice::Subagent(subagent("s", "call-1", 1)));

    let subagents = copies.into_iter().map(HubNotice::Subagent);
    assert_eq!(heard(&mut client), std::iter::once(told(&session("s", 2))).chain(subagents).collect::<Vec<_>>());
}

#[test]
fn the_new_workspace_dialogs_copies_are_in_order() {
    let feed = Feed::new();
    let mut client = feed.subscribe();
    let dialog =
        |rev| HubNotice::NewWorkspaceDraft(NewWorkspaceDraft { rev: Rev::new(rev), ..NewWorkspaceDraft::default() });

    feed.send(dialog(2));
    feed.send(dialog(1));
    feed.send(dialog(2));
    feed.send(dialog(3));

    assert_eq!(heard(&mut client), [dialog(2), dialog(3)]);
}
