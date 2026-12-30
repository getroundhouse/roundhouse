#![cfg(test)]

use agent_interface::{Activity, ExecutionReport, HandoffOutcome};

use crate::execution::tests::harness::selection;
use crate::execution::turns::Turns;

fn begin() -> ExecutionReport {
    ExecutionReport::Begin { activity: Activity::Working, takes_input: true, selection: selection() }
}

#[test]
fn a_late_answer_is_independent_of_the_next_turn() {
    let mut turns = Turns::new(selection());
    let seen = turns.observe();
    assert_eq!(*seen.borrow(), None);
    assert_eq!(turns.report(begin()), None);
    assert_eq!(turns.report(begin()), None);
    assert_eq!(*seen.borrow(), Some(1));
    assert_eq!(turns.finish(), 1);
    assert_eq!(*seen.borrow(), None);
    assert!(!turns.takes_input());
    assert_eq!(turns.report(begin()), None);
    let late = ExecutionReport::Handoff { prompt: "a".into(), outcome: HandoffOutcome::Accepted };
    assert_eq!(turns.report(late), Some(("a".into(), HandoffOutcome::Accepted)));
    assert_eq!(*seen.borrow(), Some(2));
    drop(turns);
    assert_eq!(*seen.borrow(), None);
}

#[test]
fn a_result_without_a_start_consumes_a_number_but_grants_no_input() {
    let mut turns = Turns::new(selection());
    assert_eq!(turns.finish(), 1);
    let stale = ExecutionReport::During { activity: Activity::Working, takes_input: true, selection: selection() };
    assert_eq!(turns.report(stale), None);
    assert!(!turns.takes_input());
    assert_eq!(turns.current(), None);
    assert_eq!(turns.report(begin()), None);
    assert_eq!(turns.current(), Some(2));
    assert_eq!(turns.report(ExecutionReport::Between { takes_input: true, selection: selection() }), None);
    assert_eq!(turns.current(), Some(2));
}

#[test]
fn initial_readiness_waits_for_the_launch_command_and_opens_no_turn() {
    use protocol::worker::executions::Foreground;

    let mut turns = Turns::new(selection());
    turns.report(ExecutionReport::Between { takes_input: true, selection: selection() });
    assert_eq!(turns.foreground(), Foreground::Starting);
    assert!(!turns.takes_input());
    turns.opened();
    assert_eq!(turns.foreground(), Foreground::Idle);
    assert!(turns.takes_input());
    assert_eq!(*turns.observe().borrow(), None);
}
