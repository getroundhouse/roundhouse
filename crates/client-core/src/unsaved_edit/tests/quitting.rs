//! Quitting.

use protocol::model::FilePatched;

use super::support::{READ, edited, follow, held, read_only, saving_two};
use crate::unsaved_edit::{Read, State, UnsavedEdit};

#[test]
fn quitting_hears_at_once_with_nothing_to_save_or_with_what_can_t_be_saved() {
    let mut nothing = UnsavedEdit::new(READ);
    let steps = nothing.finish();
    assert!(follow(&mut nothing, steps).finishes());

    let (mut failed, save) = saving_two();
    assert!(failed.reply(&save, read_only()).is_nothing());
    let steps = failed.finish();
    assert!(follow(&mut failed, steps).finishes());
}

/// More was typed with a save out, so the save of it waits for the first's reply, and quitting hears once both are in.
#[test]
fn quitting_hears_once_a_save_waiting_behind_another_is_answered() {
    let (mut edit, first) = saving_two();
    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());

    let steps = edit.finish();
    assert!(follow(&mut edit, steps).is_nothing());
    let after_the_first = edit.reply(&first, Ok(FilePatched::Applied { version: None }));
    assert!(!after_the_first.finishes(), "not with the second out");
    let second = after_the_first.save();

    assert!(edit.reply(&second, Ok(FilePatched::Applied { version: None })).finishes());
    assert_eq!(edit.state(), State::Saved);
}

/// A save asked for waits for a merge being made, which quitting drops, since the save is made without it.
#[test]
fn quitting_saves_at_once_rather_than_wait_for_a_merge() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let ticket = edit.ask_to_read();
    let merging = held(edit.read(ticket, Read::Text(edited(READ, 8, "NINE").into(), None)));
    let steps = edit.keyboard_left();
    assert!(follow(&mut edit, steps).is_nothing(), "the save waits for the merge");

    let steps = edit.finish();
    let save = follow(&mut edit, steps).save();
    assert!(!edit.merged(merging.made()).put_in, "the merge dropped");
    let answered = edit.reply(&save, Ok(FilePatched::AppliedOverChanges));

    assert_eq!(answered.reads.len(), 1);
    assert!(answered.finishes());
}
