//! What has to hold whatever a connection does and whichever end starts again: each message that was sent, and wasn't
//! given up on, is handled once, and answered once if it asks.

#![cfg(test)]

mod ends;
mod recorded;
mod world;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};

use world::{Step, Way, World};

fn way() -> impl Strategy<Value = Way> {
    prop_oneof![Just(Way::There), Just(Way::Back)]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => Just(Step::Tell),
        6 => Just(Step::Ask),
        1 => Just(Step::Refused),
        6 => Just(Step::Connect),
        12 => (way(), 1usize..4).prop_map(|(way, count)| Step::Write(way, count)),
        12 => (way(), 1usize..4).prop_map(|(way, count)| Step::Arrive(way, count)),
        8 => any::<usize>().prop_map(Step::Handle),
        6 => way().prop_map(Step::Ack),
        3 => Just(Step::Drop),
        2 => any::<usize>().prop_map(Step::Withdraw),
        1 => Just(Step::SenderStartsAgain),
        1 => Just(Step::SenderStartsOver),
        1 => Just(Step::ReceiverStartsAgain),
        1 => Just(Step::ReceiverReplaced),
    ]
}

/// Takes the steps between two ends, the receiver with `lines` lines of work, then lets everything through.
fn each_gets_across_once(lines: usize, steps: Vec<Step>) -> Result<(), TestCaseError> {
    let mut world = World::new(lines);
    for step in steps {
        world.take_step(step);
        prop_assert!(
            !world.a_record_is_off(),
            "after {:?}, a record doesn't hold what its outbox isn't finished with",
            step
        );
    }
    world.settle();
    prop_assert_eq!(world.broken(), Vec::<String>::new());
    Ok(())
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        cases: 2000,
        ..Config::default()
    })]

    #[test]
    fn each_message_is_handled_once_and_answered_once_whatever_drops_and_whichever_end_starts_again(
        steps in vec(step(), 0..120),
    ) {
        each_gets_across_once(1, steps)?;
    }

    /// As a hub is done with what a worker's agents say chat by chat: each line records how far it got, and nothing
    /// but the receiver's memory holds how far the connection did.
    #[test]
    fn each_message_is_handled_once_and_answered_once_by_a_receiver_whose_lines_of_work_finish_in_any_order(
        steps in vec(step(), 0..120),
    ) {
        each_gets_across_once(3, steps)?;
    }
}
