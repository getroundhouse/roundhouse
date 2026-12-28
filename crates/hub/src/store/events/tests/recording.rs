use std::collections::HashMap;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::approvals::Decision;
use protocol::event::{ContentBlock, EventTiming};
use protocol::fixtures::{allow_once, deny};
use protocol::model::{AttachmentId, Session};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::*;
use crate::store::tests::{notice, store_with_session};

pub(super) fn session(store: &Store) -> Session {
    store.get_session(&"s".into()).unwrap().session
}

#[test]
fn an_answer_from_the_person_is_when_they_were_last_active_and_nothing_else_logged_is() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let answer = |decision: Option<Decision>, by_setting| EventBody::ApprovalResolved {
        approval_id: "a".into(),
        decision: decision.map(Box::new),
        by_setting,
    };
    let sent = [
        (None, prompt("go", 0), false),
        (None, answer(Some(allow_once()), false), true),
        (None, answer(Some(deny(None)), false), true),
        (None, answer(None, false), false),
        (None, answer(Some(allow_once()), true), false),
        (Some(RunId::new(1)), answer(Some(allow_once()), false), false),
        (None, notice("x"), false),
    ];
    for (run, body, by_the_person) in sent {
        // Earlier than any clock could say, so a change can't land on the same moment.
        let forget = "UPDATE chats SET user_active_at_ms = 1; UPDATE workspaces SET user_active_at_ms = 1";
        lock(&store.writer).execute_batch(forget).unwrap();

        let appended = store.append(&"s".into(), run, &body).unwrap();

        let at = Some(appended.event.ts_ms);
        assert_eq!(session(&store).user_active_at_ms == at, by_the_person, "{body:?}");
        assert_eq!(
            store.get_workspace(&"w".into()).unwrap().user_active_at_ms == at,
            by_the_person,
            "and its workspace"
        );
        assert_eq!(appended.by_the_person, by_the_person, "{body:?}");
    }
}

pub(crate) fn prompt(text: &str, files: usize) -> EventBody {
    let shot = |n| Attachment {
        id: AttachmentId::from(format!("a{n}")),
        name: "shot.png".to_string(),
        media_type: MediaType::Png,
        size_bytes: 4,
    };
    EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying(text, Vec::from_fn(files, shot)),
        from: PromptFrom::Person,
    }
}

#[derive(Clone, Copy, Debug)]
enum Sent {
    Hub,
    Message(Option<u8>),
    Result(Option<u8>),
    /// A line with no normalized form, such as a synthetic `user` line.
    Other(Option<u8>),
    /// The agent's own word on a call that's taking a while, whose line names the call as its parent.
    Progress,
}

impl Sent {
    pub(super) fn subagent(self) -> Option<SubagentId> {
        match self {
            Sent::Hub | Sent::Progress => None,
            Sent::Message(from) | Sent::Result(from) | Sent::Other(from) => {
                from.map(|call| format!("call-{call}").into())
            }
        }
    }

    pub(super) fn body(self) -> EventBody {
        let subagent = self.subagent();
        match self {
            Sent::Hub => notice("x"),
            Sent::Message(_) => EventBody::Assistant {
                message_id: None,
                subagent,
                model: None,
                blocks: vec![ContentBlock::text("x")],
                first_index: None,
            },
            Sent::Result(_) => EventBody::AgentUser { subagent, blocks: Vec::new() },
            Sent::Other(_) => EventBody::AgentOther { kind: "user/synthetic".into(), subagent },
            Sent::Progress => EventBody::AgentOther { kind: "tool_progress".into(), subagent: None },
        }
    }
}

fn sent() -> impl Strategy<Value = Sent> {
    let from = prop::option::of(0..3u8);
    prop_oneof![
        Just(Sent::Hub),
        from.clone().prop_map(Sent::Message),
        from.clone().prop_map(Sent::Result),
        from.prop_map(Sent::Other),
        Just(Sent::Progress),
    ]
}

fn assert_placed(events: &[SessionEvent], sent: &[Sent]) -> Result<(), TestCaseError> {
    prop_assert_eq!(events.len(), sent.len());
    let mut counts = HashMap::new();
    for (event, sent) in events.iter().zip(sent) {
        let count = counts.entry(sent.subagent()).or_insert(0);
        *count += 1;
        prop_assert_eq!(&event.subagent, &sent.subagent(), "event {}", event.seq);
        prop_assert_eq!(event.place, Place::new(*count), "event {}", event.seq);
    }
    Ok(())
}

proptest! {
    #![proptest_config(Config {
        // Each case opens its own store, which is nearly all its time. 16 still fail when the migration leaves out a
        // subagent's results, its other lines or the line's type, or a subagent counts on from the agent's places.
        cases: 16,
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn each_event_takes_the_next_place_among_those_from_its_subagent(sent in prop::collection::vec(sent(), 0..40)) {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());

        let append = |sent: &Sent| store.append(&"s".into(), None, &sent.body()).unwrap().event;
        let appended: Vec<_> = sent.iter().map(append).collect();

        assert_placed(&appended, &sent)?;
        prop_assert_eq!(store.read_events(&"s".into(), Seq::new(1), u32::MAX, u64::MAX, false).unwrap(), appended);
    }

}

#[test]
fn a_read_by_place_takes_one_agent_or_subagents_events_up_to_a_seq_and_says_how_far_they_go() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    for sent in [Sent::Message(Some(0)), Sent::Hub, Sent::Result(Some(0)), Sent::Other(Some(1)), Sent::Other(Some(0))] {
        store.append(&"s".into(), None, &sent.body()).unwrap();
    }
    let call = Sent::Message(Some(0)).subagent();
    let read = |from, through, limit| {
        let places = Places { subagent: call.as_ref(), from: Place::new(from), through };
        let (events, last) = store.read_places(&"s".into(), places, limit, u64::MAX, false).unwrap();
        (events.iter().map(|event| (event.seq.get(), event.place.get())).collect::<Vec<_>>(), last.get())
    };

    assert_eq!(read(1, None, 10), (vec![(1, 1), (3, 2), (5, 3)], 3));
    assert_eq!(read(2, None, 1), (vec![(3, 2)], 3));
    assert_eq!(read(2, Some(Seq::new(4)), 10), (vec![(3, 2)], 3), "nothing recorded after the seq it stops at");
    assert_eq!(read(4, None, 10), (vec![], 3));
}

/// One past the furthest a column holds is past every event, rather than wrapping round to before the first.
#[test]
fn a_read_from_past_the_furthest_a_column_holds_reads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.append(&"s".into(), None, &notice("x")).unwrap();

    for past in [i64::MAX.unsigned_abs() + 1, u64::MAX] {
        let by_seq = store.read_events(&"s".into(), Seq::new(past), 10, u64::MAX, false).unwrap();
        let places = Places { subagent: None, from: Place::new(past), through: None };
        let (by_place, last) = store.read_places(&"s".into(), places, 10, u64::MAX, false).unwrap();

        assert!(by_seq.is_empty(), "from seq {past}: {by_seq:?}");
        assert_eq!((by_place, last), (Vec::new(), Place::new(1)), "from place {past}, and it says how far they go");
    }
}

#[test]
fn an_event_from_before_the_hub_kept_its_time_says_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let event = store.append(&"s".into(), None, &notice("observed")).unwrap().event;
    assert_eq!(event.timing, Some(EventTiming::hub(event.ts_ms)));

    lock(&store.writer).execute("UPDATE events SET occurred_at_ms = NULL", []).unwrap();

    let read = store.read_events(&"s".into(), Seq::FIRST, 1, u64::MAX, false).unwrap();
    assert_eq!(read, [SessionEvent { timing: None, ..event }]);
}
