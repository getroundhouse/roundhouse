//! Saves that keep meeting the file being written, which stop at a bound.

use patching::Applied;
use protocol::model::FilePatched;

use super::support::{READ, applied, edited, follow, saving_two};
use crate::unsaved_edit::answers::NOT_APPLIED_AT_MOST;
use crate::unsaved_edit::jobs::Save;
use crate::unsaved_edit::{Blocked, Choice, State, UnsavedEdit};

const KEEPS_CHANGING: State<'static> = State::Blocked(Blocked::Failed("Couldn't save: the file keeps changing"));

/// The file as an agent leaves it at `round`, changed away from the line typed.
fn theirs(round: usize) -> String {
    edited(READ, 8, &format!("NINE {round}"))
}

/// The save isn't applied, so the file is read, found as at `round`, and saved again over it.
fn not_applied(edit: &mut UnsavedEdit, save: &Save, round: usize) -> Save {
    let ticket = edit.reply(save, Ok(FilePatched::NotApplied)).read();
    let again = edit.read_as(ticket, Some(&theirs(round))).save();
    assert_eq!(edit.state(), State::Saving, "round {round}");
    assert!(matches!(applied(&again, &theirs(round)), Applied::AsMade(_)), "round {round}");
    again
}

/// `rounds` saves in a row not applied, from `save`, giving the save that's out after them.
fn not_applied_for(edit: &mut UnsavedEdit, mut save: Save, rounds: usize) -> Save {
    for round in 0..rounds {
        save = not_applied(edit, &save, round);
    }
    save
}

/// Each save is read and made again, until the last the bound allows, whose reply blocks the edit with why. The file
/// is read once more, so trying again starts from it, and nothing more is saved.
#[test]
fn saves_not_applied_in_a_row_stop_at_the_bound_and_say_why() {
    let (mut edit, save) = saving_two();
    let last = not_applied_for(&mut edit, save, NOT_APPLIED_AT_MOST - 1);

    let ticket = edit.reply(&last, Ok(FilePatched::NotApplied)).read();
    assert_eq!(edit.state(), KEEPS_CHANGING);
    let read = edit.read_as(ticket, Some(&theirs(NOT_APPLIED_AT_MOST)));

    assert!(read.saves.is_empty() && read.reads.is_empty(), "{read:?}");
    assert_eq!(read.put_in, [edited(&theirs(NOT_APPLIED_AT_MOST), 1, "TWO")]);
    assert_eq!(edit.state(), KEEPS_CHANGING);
}

/// A save applied, a choice on the bar, or anything typed starts the count again.
#[test]
fn a_save_applied_or_what_the_person_does_starts_the_count_again() {
    let (mut edit, save) = saving_two();
    let last = not_applied_for(&mut edit, save, NOT_APPLIED_AT_MOST - 1);
    assert!(edit.reply(&last, Ok(FilePatched::Applied { version: None })).is_nothing());
    let saved = edit.texts().0.to_string();
    assert!(edit.type_in(&edited(&saved, 2, "THREE")).is_nothing());
    let steps = edit.keyboard_left();
    let save = follow(&mut edit, steps).save();

    let last = not_applied_for(&mut edit, save, NOT_APPLIED_AT_MOST - 1);
    let shown = edit.texts().1.to_string();
    assert!(edit.type_in(&edited(&shown, 3, "FOUR")).is_nothing(), "typed while it's out");
    let last = not_applied_for(&mut edit, last, NOT_APPLIED_AT_MOST - 1);

    let ticket = edit.reply(&last, Ok(FilePatched::NotApplied)).read();
    assert_eq!(edit.state(), KEEPS_CHANGING);
    assert!(edit.read_as(ticket, Some(&theirs(0))).saves.is_empty());
}

/// `Try again` saves again, and goes round as many times again before it stops.
#[test]
fn try_again_saves_and_starts_the_count_again() {
    let (mut edit, save) = saving_two();
    let last = not_applied_for(&mut edit, save, NOT_APPLIED_AT_MOST - 1);
    let ticket = edit.reply(&last, Ok(FilePatched::NotApplied)).read();
    assert!(edit.read_as(ticket, Some(&theirs(0))).saves.is_empty());

    let steps = edit.choose(Choice::SaveMine);
    let again = follow(&mut edit, steps).save();

    assert_eq!(edit.state(), State::Saving);
    let last = not_applied_for(&mut edit, again, NOT_APPLIED_AT_MOST - 1);
    assert!(edit.reply(&last, Ok(FilePatched::Applied { version: None })).is_nothing());
    assert_eq!(edit.state(), State::Saved);
}
