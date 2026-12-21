use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::super::Law;
use super::log::*;
use crate::capability::calls::Call;
use crate::capability::calls::call::{MessageSubagent, WaitForSubagents};
use crate::event::EventBody;
use crate::fixtures::{subagent_started, typed_call};

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    #[test]
    fn results_in_either_message_need_one_earlier_call_in_the_same_conversation(
        assistant in any::<bool>(), resumed in any::<bool>(), duplicate in any::<bool>(), child in any::<bool>()
    ) {
        let mut log = vec![from_run(1, 1, said(vec![call("t"), call("unanswered")]))];
        let mut expected = vec![];
        let run = if resumed { 2 } else { 1 };
        if duplicate {
            log.push(from_run(run, 2, EventBody::AgentUser { subagent: Some("child".into()), blocks: vec![call("t")] }));
            expected.push((Law::UniqueCall, 2));
        }
        let subagent = child.then(|| "child".into());
        let blocks = vec![result("t")];
        let body = if assistant {
            EventBody::Assistant { message_id: None, model: None, first_index: None, subagent, blocks }
        } else {
            EventBody::AgentUser { subagent, blocks }
        };
        log.push(from_run(run, 3, body));
        if duplicate || child {
            expected.push((Law::ResultFollowsCall, 3));
        }
        prop_assert_eq!(breaches(&log, &claims()), expected);
    }
}

#[test]
fn empty_ids_cannot_pair_and_members_are_checked_in_order() {
    let log = [
        from_run(1, 1, said(vec![call(""), result("")])),
        from_run(1, 2, sent_back(vec![result("a"), call("a"), result("a")])),
        from_run(1, 3, said(vec![result("a")])),
    ];
    assert_eq!(
        breaches(&log, &claims()),
        [(Law::UniqueCall, 1), (Law::ResultFollowsCall, 1), (Law::ResultFollowsCall, 2), (Law::ResultFollowsCall, 3)]
    );
}

fn start(id: &str, child: &str) -> EventBody {
    let mut body = subagent_started(id, true);
    let EventBody::SubagentStarted { subagent, .. } = &mut body else { unreachable!() };
    *subagent = Some(child.into());
    body
}

#[test]
fn only_a_launch_creates_one_child_and_a_followup_can_name_the_launch_or_a_message_to_that_child() {
    let send =
        typed_call("send", Call::MessageSubagent(MessageSubagent { subagent: "a".into(), message: "more".into() }));
    let wait = typed_call(
        "wait",
        Call::WaitForSubagents(WaitForSubagents { subagents: vec!["a".into(), "b".into()], timeout_ms: None }),
    );
    let log = [
        from_run(1, 1, said(vec![launch("first"), launch("second"), send, wait])),
        from_run(1, 2, start("missing", "a")),
        from_run(1, 3, start("wait", "a")),
        from_run(1, 4, start("send", "a")),
        from_run(1, 5, start("first", "a")),
        from_run(1, 6, subagent_ended("a")),
        from_run(2, 7, start("send", "a")),
        from_run(2, 8, subagent_ended("a")),
        from_run(2, 9, start("first", "a")),
        from_run(2, 10, start("first", "b")),
        from_run(2, 11, start("second", "a")),
        from_run(2, 12, start("second", "b")),
        from_run(2, 13, start("send", "b")),
        from_run(2, 14, start("wait", "b")),
    ];
    assert_eq!(breaches(&log, &claims()), [2, 3, 4, 10, 11, 13, 14].map(|seq| (Law::SubagentLaunch, seq)));
}

#[test]
fn a_new_process_can_answer_a_call_only_in_the_conversation_that_made_it() {
    let init = |id: &str| crate::fixtures::conversation_opened(id.into());
    let log = [
        from_run(1, 1, init("original")),
        from_run(1, 2, said(vec![call("t"), launch("spawn")])),
        from_run(2, 3, init("other")),
        from_run(2, 4, sent_back(vec![result("t")])),
        from_run(2, 5, start("spawn", "a")),
        from_run(3, 6, init("original")),
        from_run(3, 7, sent_back(vec![result("t")])),
        from_run(3, 8, start("spawn", "a")),
    ];
    assert_eq!(breaches(&log, &claims()), [(Law::ResultFollowsCall, 4), (Law::SubagentLaunch, 5)]);
}

#[test]
fn a_legacy_start_still_reads_but_a_new_launch_must_name_its_child() {
    let legacy = crate::fixtures::events::subagent_started("spawn", "reviewer", "Review", "Check");
    assert_eq!(legacy.subagent_started(), Some("spawn".into()));
    let log = [from_run(1, 1, said(vec![launch("spawn")])), from_run(1, 2, legacy)];
    assert_eq!(breaches(&log, &claims()), [(Law::SubagentLaunch, 2)]);
}
