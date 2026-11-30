//! What has to hold whatever a connection does and whichever end starts again: each message that was sent, and wasn't
//! given up on, is handled once, and answered once if it asks.

#![cfg(test)]

mod ends;
mod link;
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

fn link_step() -> impl Strategy<Value = link::Step> {
    use link::Step;
    prop_oneof![
        5 => Just(Step::Tell),
        5 => Just(Step::Ask),
        3 => Just(Step::Call),
        4 => Just(Step::Say),
        5 => Just(Step::Connect),
        14 => (way(), 1usize..4).prop_map(|(way, count)| Step::Write(way, count)),
        14 => (way(), 1usize..4).prop_map(|(way, count)| Step::Arrive(way, count)),
        8 => any::<usize>().prop_map(Step::Handle),
        3 => Just(Step::Reply),
        2 => Just(Step::Drop),
        2 => any::<usize>().prop_map(Step::Withdraw),
        1 => Just(Step::LateFrame),
        1 => Just(Step::LateDrop),
        1 => Just(Step::FirstStartsAgain),
        1 => Just(Step::SecondStartsAgain),
        1 => Just(Step::SecondReplaced),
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

    /// Two ends of a link that keep nothing but in memory, as [`delivery::End`] is. What asks is answered once,
    /// though the end that took it starts again before it answers. What has to arrive is taken once by each life of
    /// the end it's for, and the record that end keeps of what it handled, which is the model's and not the crate's,
    /// is what has it handled once across them. A call ends one way, replied to or lost. Each connection brings what
    /// it starts with, then what was kept, then the rest, in the order it was sent, and nothing of an earlier
    /// connection reaches it.
    #[test]
    fn everything_crosses_a_link_in_order_and_whatever_is_asked_ends_one_way(steps in vec(link_step(), 0..140)) {
        let mut link = link::Link::new();
        for step in steps {
            link.take_step(step);
        }
        link.settle();
        prop_assert_eq!(link.broken(), Vec::<String>::new());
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
