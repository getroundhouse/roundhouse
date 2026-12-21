use protocol::capability::calls::Call;
use protocol::capability::calls::call::{MessageSubagent, WaitForSubagents};
use protocol::event::{EventBody, TaskChange, TaskOutcome};
use protocol::model::Seq;

use super::*;

#[test]
fn a_wait_or_a_send_to_a_different_child_cannot_explain_a_start() {
    let child = "one".into();
    let at = Occurrence { seq: Seq::FIRST, member: 0 };
    let launch = CallSite { at, document: None, launch: true, target: None, untranslated: false };
    for call in [
        Call::WaitForSubagents(WaitForSubagents { subagents: vec!["one".into(), "two".into()], timeout_ms: None }),
        Call::MessageSubagent(MessageSubagent { subagent: "two".into(), message: "go".into() }),
    ] {
        let site = CallSite::new(Occurrence { seq: at.seq.next(), member: 0 }, None, &call);
        assert_eq!(Turn::first(&child, Some(&site), false), Turn::default());
        assert_eq!(Turn::again(&child, &launch, Some(&site)), Turn { launch: Some(at), cause: None });
    }
}

#[test]
fn only_an_ending_can_supply_an_outcome() {
    for (change, outcome, expected) in [
        (TaskChange::Started, Some(TaskOutcome::Failed), false),
        (TaskChange::Ended, None, false),
        (TaskChange::Ended, Some(TaskOutcome::Unknown), true),
    ] {
        let body = EventBody::TaskChanged { task: "t".into(), call: Some("a".into()), change, outcome };
        let mut seen = None;
        visit(&body, |_, fact| {
            let Evidence::Task(task) = fact else { unreachable!() };
            seen = Some(task.outcome);
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(seen, Some(expected));
    }
}
