use super::*;
use crate::stamp::{Number, Numbering, Stamp};

const NUMBERING: Numbering = Numbering::new(7);

fn stamp(number: u64) -> Stamp {
    Stamp { numbering: NUMBERING, number: Number::new(number) }
}

fn earlier_numberings(number: u64) -> Stamp {
    Stamp { numbering: Numbering::new(6), number: Number::new(number) }
}

/// Everything the connection is given to write now.
fn written(outbox: &mut Outbox<&'static str>) -> Vec<(u64, &'static str)> {
    std::iter::from_fn(|| outbox.next_to_write().map(|(stamp, message)| (stamp.number.get(), *message))).collect()
}

fn unsettled(outbox: &Outbox<&'static str>) -> Vec<(u64, &'static str, Until)> {
    outbox.unsettled().map(|(stamp, message, until)| (stamp.number.get(), *message, until)).collect()
}

#[test]
fn a_connection_is_given_each_message_once_and_the_next_one_what_the_other_end_didnt_get() {
    let mut outbox = Outbox::new(NUMBERING);
    outbox.send("a", Until::Taken);
    outbox.send("b", Until::Taken);
    let before_any_connection = written(&mut outbox);
    outbox.connected(None);
    let first = written(&mut outbox);
    outbox.send("c", Until::Taken);
    let then = written(&mut outbox);
    outbox.disconnected();

    outbox.connected(Some(stamp(1)));

    assert!(before_any_connection.is_empty());
    assert_eq!((first, then), (vec![(1, "a"), (2, "b")], vec![(3, "c")]));
    assert_eq!(written(&mut outbox), [(2, "b"), (3, "c")], "what it wasn't said to have, again, in order");
}

#[test]
fn what_the_other_end_has_is_finished_with_unless_it_asks_for_an_answer() {
    let mut outbox = Outbox::new(NUMBERING);
    outbox.send("told", Until::Taken);
    outbox.send("asked", Until::Answered);
    outbox.send("told later", Until::Taken);

    outbox.taken(stamp(2));
    outbox.connected(Some(stamp(2)));

    assert_eq!(unsettled(&outbox), [(2, "asked", Until::Answered), (3, "told later", Until::Taken)]);
    assert_eq!(written(&mut outbox), [(3, "told later")], "what waits for its answer isn't written again");
    assert_eq!(outbox.numbered(), Number::new(3));
}

#[test]
fn an_answer_finishes_the_message_it_names_once() {
    let mut outbox = Outbox::new(NUMBERING);
    let taken_first = outbox.send("taken first", Until::Answered);
    let answered_first = outbox.send("answered first", Until::Answered);
    let told = outbox.send("told", Until::Taken);
    outbox.taken(taken_first);

    let answers = [earlier_numberings(1), taken_first, taken_first, answered_first, told, stamp(9)];
    let answered = answers.map(|to| outbox.answered(to));

    let none = None;
    assert_eq!(answered, [none, Some("taken first"), none, Some("answered first"), none, none]);
    assert_eq!(unsettled(&outbox), [(3, "told", Until::Taken)], "which asked for none, and waits to be taken");
}

#[test]
fn what_was_reached_of_another_numbering_says_nothing_of_this_one() {
    let mut outbox = Outbox::new(NUMBERING);
    outbox.send("a", Until::Taken);

    outbox.taken(earlier_numberings(9));
    outbox.connected(Some(earlier_numberings(9)));

    assert_eq!(written(&mut outbox), [(1, "a")]);
}

#[test]
fn a_message_its_record_refuses_is_never_written_and_its_number_is_skipped() {
    let mut outbox = Outbox::new(NUMBERING);
    let mut recorded = Vec::new();
    let mut record = |stamp: Stamp, message: &&'static str| {
        if *message == "refused" {
            return Err("the record is full");
        }
        recorded.push((stamp.number.get(), *message));
        Ok(())
    };

    let first = outbox.send_recorded("a", Until::Taken, &mut record);
    let refused = outbox.send_recorded("refused", Until::Taken, &mut record);
    let next = outbox.send_recorded("b", Until::Taken, &mut record);
    outbox.connected(None);

    assert_eq!((first, refused, next), (Ok(stamp(1)), Err("the record is full"), Ok(stamp(3))));
    assert_eq!(recorded, [(1, "a"), (3, "b")], "each recorded before it could be written");
    assert_eq!(written(&mut outbox), [(1, "a"), (3, "b")]);
}

#[test]
fn withdrawing_a_message_says_whether_the_other_end_can_have_it() {
    let mut outbox = Outbox::new(NUMBERING);
    let taken = outbox.send("taken", Until::Answered);
    let written_only = outbox.send("written", Until::Answered);
    let unsent = outbox.send("unsent", Until::Taken);
    outbox.connected(None);
    outbox.next_to_write();
    outbox.next_to_write();
    outbox.taken(taken);

    let withdrawn = [taken, written_only, unsent, unsent, earlier_numberings(2)].map(|stamp| outbox.withdraw(stamp));

    let [taken_was, written_only_was, unsent_was, again, another_outboxes] = withdrawn;
    assert_eq!(taken_was, Withdrawn::NotKept);
    assert_eq!((written_only_was, unsent_was), (Withdrawn::MaybeTaken("written"), Withdrawn::Unsent("unsent")));
    assert_eq!((again, another_outboxes), (Withdrawn::NotKept, Withdrawn::NotKept));
    assert!(written(&mut outbox).is_empty(), "and neither is written again");
    assert_eq!(outbox.answered(written_only), None, "nor is its answer waited for");
    assert_eq!(outbox.answered(taken), Some("taken"), "what the other end has still waits for its answer");
}

#[test]
fn one_made_again_from_its_record_carries_on_its_numbers_and_writes_what_it_hadnt_finished_with() {
    let record = [(Number::new(4), "d", Until::Taken), (Number::new(2), "b", Until::Answered)];
    let mut outbox = Outbox::resumed(NUMBERING, Number::new(5), record);

    let next = outbox.send("f", Until::Taken);
    let may_have_gone = outbox.withdraw(stamp(4));
    outbox.connected(None);

    assert_eq!(next, stamp(6));
    assert_eq!(may_have_gone, Withdrawn::MaybeTaken("d"), "an earlier process may have written it");
    assert_eq!(written(&mut outbox), [(2, "b"), (6, "f")]);
    assert_eq!(outbox.answered(stamp(2)), Some("b"), "the record says what an answer is to, whoever asked");
}

#[test]
fn once_the_other_end_is_gone_for_good_everything_unfinished_is_given_up_oldest_first() {
    let mut outbox = Outbox::new(NUMBERING);
    let asked = outbox.send("asked", Until::Answered);
    outbox.send("told", Until::Taken);
    outbox.connected(Some(asked));

    let given_up = outbox.gone();

    assert_eq!(given_up, [(stamp(1), "asked", Until::Answered), (stamp(2), "told", Until::Taken)]);
    assert!(written(&mut outbox).is_empty(), "nothing of it reaches whatever takes the other end's place");
    assert_eq!((outbox.answered(asked), outbox.unsettled().count()), (None, 0));
}
