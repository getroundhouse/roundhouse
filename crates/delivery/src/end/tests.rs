use super::*;
use crate::outbox::Withdrawn;
use crate::stamp::{Numbering, Stamp};

type Messages = End<&'static str, u32>;
type Brought = Arrived<&'static str, &'static str, u32>;

fn end(numbering: u64) -> Messages {
    End::new(Numbering::new(numbering))
}

/// Everything `from` has to write now, read by `to`: what each frame brought.
fn cross(from: &mut Messages, on: Connection, to: &mut Messages, at: Connection) -> Vec<Brought> {
    std::iter::from_fn(|| from.write(on)).filter_map(|frame| to.read(at, frame)).collect()
}

/// A connection between the two, on which each has said hello.
fn connect(a: &mut Messages, b: &mut Messages) -> (Connection, Connection) {
    let ((on, _), (at, _)) = (a.connected([], []), b.connected([], []));
    cross(a, on, b, at);
    cross(b, at, a, on);
    (on, at)
}

fn messages(brought: &[Brought]) -> Vec<&'static str> {
    let message = |brought: &Brought| match brought {
        Arrived::Delivered { message, .. } | Arrived::Call { message, .. } | Arrived::Said { message } => *message,
        Arrived::Answer { answer, .. } => *answer,
        Arrived::Reply { reply, .. } => *reply,
    };
    brought.iter().map(message).collect()
}

fn stamp_of(brought: &[Brought], wanted: &str) -> Stamp {
    let stamp = |brought: &Brought| match brought {
        Arrived::Delivered { stamp, message, .. } if *message == wanted => Some(*stamp),
        Arrived::Delivered { .. }
        | Arrived::Answer { .. }
        | Arrived::Call { .. }
        | Arrived::Reply { .. }
        | Arrived::Said { .. } => None,
    };
    brought.iter().find_map(stamp).expect("it arrived")
}

#[test]
fn a_connection_carries_what_its_first_said_then_what_was_kept_then_the_rest_in_the_order_it_was_sent() {
    let (mut a, mut b) = (end(1), end(2));
    a.tell("kept before");
    let ((on, _), (at, _)) = (a.connected(["a setting"], ["a picture"]), b.connected([], []));
    a.say("said early");
    a.tell("kept after");
    a.say("said after");

    let before_the_others_hello: Vec<_> = std::iter::from_fn(|| a.write(on)).collect();
    cross(&mut b, at, &mut a, on);
    let after = cross(&mut a, on, &mut b, at);

    assert_eq!(before_the_others_hello, [Frame::Hello { reached: None }], "it doesn't know yet where to carry on");
    let in_order = ["a setting", "kept before", "a picture", "said early", "kept after", "said after"];
    assert_eq!(messages(&after), in_order);
}

#[test]
fn what_asks_is_kept_until_its_answer_and_holds_up_nothing_sent_after_it() {
    let (mut a, mut b) = (end(1), end(2));
    a.ask("setup", 7);
    a.tell("an event");
    let (on, at) = connect(&mut a, &mut b);
    let arrived = cross(&mut a, on, &mut b, at);
    b.done(stamp_of(&arrived, "an event"));
    cross(&mut b, at, &mut a, on);
    let kept_while_setup_runs = a.kept();

    a.disconnected(on);
    b.disconnected(at);
    let (on, at) = connect(&mut a, &mut b);
    let asked_again: Vec<_> = std::iter::from_fn(|| a.write(on)).collect();
    let arrived_again: Vec<_> = asked_again.iter().cloned().filter_map(|frame| b.read(at, frame)).collect();
    b.answer(stamp_of(&arrived, "setup"), "set up");
    let answered = cross(&mut b, at, &mut a, on);
    let answered_again = cross(&mut b, at, &mut a, on);

    assert_eq!(kept_while_setup_runs, 1, "the event is let go of, though the setup before it isn't answered");
    assert_eq!(asked_again.len(), 1, "each connection is given it again until it's answered");
    assert!(arrived_again.is_empty(), "and the end still at work on it drops the repeat");
    assert_eq!(answered, [Arrived::Answer { asked: "setup", waiter: 7, answer: "set up" }]);
    assert!(answered_again.is_empty());
    assert_eq!(a.kept(), 0);
}

#[test]
fn an_end_that_took_what_was_asked_and_started_again_before_answering_is_asked_again() {
    let (mut a, mut b) = (end(1), end(2));
    a.ask("setup", 7);
    let (on, at) = connect(&mut a, &mut b);
    cross(&mut a, on, &mut b, at);
    cross(&mut b, at, &mut a, on);

    let mut started_again = end(3);
    a.disconnected(on);
    let (on, at) = connect(&mut a, &mut started_again);
    let arrived = cross(&mut a, on, &mut started_again, at);
    started_again.answer(stamp_of(&arrived, "setup"), "set up");

    assert_eq!(messages(&cross(&mut started_again, at, &mut a, on)), ["set up"]);
}

#[test]
fn an_answer_to_what_an_earlier_life_of_an_end_asked_reaches_nobody_and_is_let_go_of() {
    let (mut a, mut b) = (end(1), end(2));
    a.ask("setup", 7);
    let (on, at) = connect(&mut a, &mut b);
    let arrived = cross(&mut a, on, &mut b, at);
    b.answer(stamp_of(&arrived, "setup"), "set up");

    let mut started_again = end(9);
    b.disconnected(at);
    let (at, on) = connect(&mut b, &mut started_again);
    let brought = cross(&mut b, at, &mut started_again, on);
    cross(&mut started_again, on, &mut b, at);

    assert!(brought.is_empty(), "nothing here asked");
    assert_eq!(b.kept(), 0, "and the answer isn't kept for good");
}

#[test]
fn a_call_fails_with_its_connection() {
    let (mut a, mut b) = (end(1), end(2));
    let with_no_connection = a.call("status", 1);
    let (on, at) = connect(&mut a, &mut b);
    let made = a.call("status", 2);
    let called = cross(&mut a, on, &mut b, at);
    let Some(Arrived::Call { call, message: "status" }) = called.into_iter().next() else { panic!("it was called") };

    let waited = a.disconnected(on);
    b.disconnected(at);
    let (on, _) = connect(&mut a, &mut b);
    let replied_late = b.reply(call, "clean");
    a.call("status", 3).expect("there's a connection");
    let reply_to_the_lost_one = a.read(on, Frame::Reply { id: made.expect("it was made"), message: "clean" });

    assert_eq!(with_no_connection, Err(1), "nothing is there to reply");
    assert_eq!(waited, [2], "its reply won't come");
    assert!(!replied_late, "a reply goes only on the connection the call was made on");
    assert_eq!(reply_to_the_lost_one, None, "and one that came all the same isn't taken for another call's");
}

#[test]
fn a_frame_or_an_end_from_an_earlier_connection_changes_nothing_of_the_one_there_is() {
    let (mut a, mut b) = (end(1), end(2));
    let (old_on, old_at) = connect(&mut a, &mut b);
    a.say("on the old one");
    let late = a.write(old_on).expect("it was said");

    let (on, at) = connect(&mut a, &mut b);
    let from_the_old = b.read(old_at, late);
    let lost_by_the_old_ending = a.disconnected(old_on);
    a.say("on the new one");

    assert_eq!(from_the_old, None);
    assert!(lost_by_the_old_ending.is_empty());
    assert_eq!((a.connection(), a.write(old_on)), (Some(on), None));
    assert_eq!(messages(&cross(&mut a, on, &mut b, at)), ["on the new one"]);
}

#[test]
fn once_the_other_end_is_gone_for_good_everyone_who_waited_is_given_up_and_nothing_is_kept() {
    let (mut a, mut b) = (end(1), end(2));
    let (on, _) = connect(&mut a, &mut b);
    a.ask("setup", 1);
    a.tell("an event");
    a.call("status", 2).expect("there's a connection");

    let waited = a.gone();

    assert_eq!(waited, [1, 2]);
    assert_eq!((a.kept(), a.write(on), a.say("anything")), (0, None, false));
}

#[test]
fn what_was_taken_back_isnt_written_again_and_its_answer_reaches_nobody() {
    let (mut a, mut b) = (end(1), end(2));
    let unsent = a.ask("never written", 1);
    let (on, at) = connect(&mut a, &mut b);
    let written = a.ask("written", 2);
    let arrived = cross(&mut a, on, &mut b, at);

    let taken_back = [a.withdraw(unsent), a.withdraw(written), a.withdraw(written)];
    b.answer(stamp_of(&arrived, "written"), "done all the same");
    let answered = cross(&mut b, at, &mut a, on);

    assert_eq!(messages(&arrived), ["never written", "written"], "both were written before either was taken back");
    let both_may_be_taken = [Withdrawn::MaybeTaken("never written"), Withdrawn::MaybeTaken("written")];
    assert_eq!(taken_back[..2], both_may_be_taken);
    assert_eq!(taken_back[2], Withdrawn::NotKept);
    assert!(answered.is_empty());
}
