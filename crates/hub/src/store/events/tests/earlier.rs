//! Each row is read alone, as a window that holds nothing else would have it.

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::turns::OwnTurn;
use protocol::client::reader::{Body, Document, Item, ItemId};
use protocol::client::window::{Filter, Window};
use protocol::event::{Again, AgentTask, EndedTask, EventBody, Started, TaskKind, TaskOutcome, Try, TurnOutcome};
use protocol::fixtures::events::{command, taken, text, user_prompt};
use protocol::fixtures::{full_access, plan_mode, request_failed, turn_ended, turn_init};
use protocol::model::Seq;

use super::links::verify_replay;
use crate::store::tests::store_with_session;
use crate::store::{Store, lock};

pub(in crate::store) fn picked_up(task: &str) -> EventBody {
    let task = AgentTask::new(task, TaskKind::Command);
    EventBody::OwnTurn(OwnTurn::TaskEnded {
        ended: vec![EndedTask { task, outcome: TaskOutcome::Finished, wait: None }],
    })
}

pub(in crate::store) fn again(previous: u64, times: u32) -> EventBody {
    let mut failed = request_failed("limited", None);
    let EventBody::RequestFailed { again, .. } = &mut failed else { unreachable!() };
    *again = Some(Again { previous: Seq::new(previous), times });
    failed
}

fn failed() -> EventBody {
    request_failed("limited", None)
}

pub(in crate::store) fn refused() -> EventBody {
    let mut ended = turn_ended(TurnOutcome::Error);
    let EventBody::TurnEnded { request_failed, .. } = &mut ended else { unreachable!() };
    *request_failed = true;
    ended
}

fn changed_to(mode: ApprovalMode) -> EventBody {
    EventBody::AgentMode { mode, from: None }
}

/// Each a second after the one before.
fn record(store: &Store, bodies: &[EventBody]) {
    let events: Vec<_> = (1..).map(|second| second * 1_000).zip(bodies.iter().cloned()).collect();
    store.seed_events(&"s".into(), &events).unwrap();
    verify_replay(store);
}

pub(in crate::store) fn alone(store: &Store, seq: u64) -> Item {
    let item = ItemId { seq: Seq::new(seq), member: 0 };
    let window = Window::Around { filter: Filter::Conversation, item, before: 0, after: 0 };
    let doc = Document { chat: "s".into(), child: None };
    let mut read = store.subscription_batch(&doc, window, Seq::default(), None).unwrap();
    assert_eq!(read.items.len(), 1);
    read.items.remove(0)
}

fn tries(store: &Store, seq: u64) -> Vec<Try> {
    let Body::RequestFailed { tries, .. } = alone(store, seq).body else { panic!("{seq} isn't a failure") };
    tries
}

fn started(tries: &[Try]) -> Vec<String> {
    let said = |one: &Try| match &one.started {
        Started::Tasks { ended } => ended.iter().map(|end| end.task.id.to_string()).collect::<Vec<_>>().join(", "),
        Started::Prompt => "prompt".into(),
        Started::Partway => "partway".into(),
        Started::ByItself => "by itself".into(),
        Started::Unknown => "unknown".into(),
    };
    tries.iter().map(said).collect()
}

fn said_in(store: &Store, seqs: impl IntoIterator<Item = u64>) -> Vec<Option<u64>> {
    seqs.into_iter().map(|seq| alone(store, seq).said_in.map(Seq::get)).collect()
}

/// What the CLI does while limited: a prompt refused, then a turn the agent started by itself refused at once, another
/// that came to nothing, and one refused again.
#[test]
fn the_newest_failure_in_a_row_says_every_try_and_the_rows_it_stands_for_name_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    record(
        &store,
        &[
            user_prompt("Build it"),          // 1
            taken(Seq::FIRST),                // 2
            failed(),                         // 3
            refused(),                        // 4
            picked_up("build"),               // 5
            again(3, 2),                      // 6
            refused(),                        // 7
            picked_up("links"),               // 8
            turn_ended(TurnOutcome::Success), // 9
            picked_up("tests"),               // 10
            again(6, 3),                      // 11
            refused(),                        // 12
        ],
    );

    let newest = tries(&store, 11);
    assert_eq!(started(&newest), ["prompt", "build", "tests"], "the turn that came to nothing isn't a try");
    assert_eq!(
        newest.iter().map(|one| (one.from.get(), one.at_ms)).collect::<Vec<_>>(),
        [(1, 1_000), (5, 5_000), (10, 10_000)]
    );
    let (second, third) = (Some(6), Some(11));
    assert_eq!(
        said_in(&store, [1].into_iter().chain(3..=12)),
        [None, second, None, second, third, None, third, third, third, None, None],
        "the prompt and the end of each refused turn stay"
    );
}

#[test]
fn work_and_a_turn_no_failure_followed_are_said_where_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    record(
        &store,
        &[
            user_prompt("Build it"),
            failed(),
            refused(),
            picked_up("build"),
            command("m", "c", "make", None),
            failed(),
            refused(),
            picked_up("links"),
            turn_ended(TurnOutcome::Success),
        ],
    );

    assert_eq!(said_in(&store, 1..=9), [None; 9]);
    assert_eq!(started(&tries(&store, 6)), ["partway"]);
}

#[test]
fn a_try_started_with_whatever_came_last_before_it() {
    let read = |bodies: &[EventBody]| {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        record(&store, bodies);
        let last = u64::try_from(bodies.len()).unwrap();
        (tries(&store, last), said_in(&store, [1]))
    };

    let (refused_at_once, first) = read(&[picked_up("build"), failed()]);
    assert_eq!((started(&refused_at_once), first), (vec!["build".into()], vec![Some(2)]));

    let (asked_since, first) = read(&[picked_up("build"), user_prompt("And the links?"), taken(Seq::new(2)), failed()]);
    assert_eq!((started(&asked_since), first), (vec!["prompt".into()], vec![None]), "the turn's line stays");

    // The agent took it only after the work it was sent during.
    let steered =
        [user_prompt("Build it"), user_prompt("And the links?"), text("m", "Building."), taken(Seq::new(2)), failed()];
    let (steered, _) = read(&steered);
    assert_eq!(started(&steered), ["prompt"]);
    assert_eq!(steered[0].from, Seq::new(2));

    let unsaid = [user_prompt("Build it"), turn_ended(TurnOutcome::Success), turn_init(None), failed()];
    let (unsaid, _) = read(&unsaid);
    assert_eq!(started(&unsaid), ["by itself"]);
    assert_eq!(unsaid[0].at_ms, 3_000, "as its turn started");
}

#[test]
fn a_subagents_failure_and_one_that_names_no_earlier_failure_have_no_other_tries() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut subagents = request_failed("limited", Some("child"));
    let EventBody::RequestFailed { tries: claimed, .. } = &mut subagents else { unreachable!() };
    claimed.push(Try { from: Seq::FIRST, started: Started::Prompt, at_ms: 0 });
    record(&store, &[user_prompt("Build it"), taken(Seq::FIRST), subagents, again(4, 2), again(1, 2)]);

    let events = store.read_events(&"s".into(), Seq::new(3), 1, u64::MAX, false).unwrap();
    assert!(matches!(&events[0].body, EventBody::RequestFailed { tries, .. } if tries.is_empty()), "only the hub says");
    assert_eq!(started(&tries(&store, 4)), ["prompt"], "it names itself");
    assert_eq!(started(&tries(&store, 5)), ["prompt"], "it names the prompt");
}

#[test]
fn a_long_row_of_failures_keeps_its_newest_tries() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut bodies = vec![user_prompt("Build it"), failed()];
    for times in 2..=40 {
        let previous = u64::try_from(bodies.len()).unwrap();
        bodies.extend([picked_up(&format!("task {times}")), again(previous, times)]);
    }
    record(&store, &bodies);

    let kept = started(&tries(&store, 80));
    assert_eq!(kept.len(), 32);
    assert_eq!((kept[0].as_str(), kept[31].as_str()), ("task 9", "task 40"));
}

#[test]
fn a_change_of_mode_says_the_mode_before_it_however_far_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut bodies = vec![changed_to(plan_mode()), turn_init(Some(plan_mode())), changed_to(full_access())];
    bodies.extend((0..80).map(|_| turn_init(None)));
    bodies.push(changed_to(plan_mode()));
    record(&store, &bodies);

    let from = |seq| {
        let Body::AgentMode { from, .. } = alone(&store, seq).body else { panic!("{seq} isn't a change of mode") };
        from
    };
    assert_eq!(from(1), None, "the agent hadn't said");
    assert_eq!(from(3), Some(plan_mode()), "as a turn started");
    assert_eq!(from(84), Some(full_access()));
}

#[test]
fn a_turns_end_names_the_last_reply_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    record(
        &store,
        &[
            user_prompt("Sort out the sidebar"),
            text("m1", "On it."),
            text("m2", "Done."),
            turn_ended(TurnOutcome::Success),
            user_prompt("And narrow windows?"),
            turn_ended(TurnOutcome::Cancelled),
        ],
    );

    let reply = |seq| {
        let Body::TurnEnded { reply, .. } = alone(&store, seq).body else { panic!("{seq} isn't a turn's end") };
        reply
    };
    assert_eq!(reply(4), Some("m2".into()));
    assert_eq!(reply(6), None, "it sent none");
}

/// A body no build can read is left out rather than stopping what's recorded after it.
#[test]
fn an_unreadable_event_doesnt_stop_what_is_recorded_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    record(&store, &[changed_to(plan_mode()), text("m", "On it."), picked_up("build"), failed()]);
    lock(&store.writer).execute("UPDATE events SET body='?' WHERE seq<=4", []).unwrap();

    let after = [changed_to(full_access()), turn_ended(TurnOutcome::Success), again(4, 2)];
    for body in &after {
        store.append(&"s".into(), None, body, None, None, None).unwrap();
    }
    assert_eq!(started(&tries(&store, 7)), ["by itself"]);
}
