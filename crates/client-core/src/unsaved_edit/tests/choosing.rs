//! The person's choices on a blocked edit's bar.

use patching::Applied;
use protocol::model::{FilePatched, FileVersion, TextHash};

use super::support::{READ, applied, edited, follow, held, read_only, saving_two};
use crate::unsaved_edit::{Blocked, Choice, Read, ReadIn, State, UnsavedEdit};

/// `READ` typed as `TWO` on its second line, and an agent's change to the same line, `2`, and to its ninth.
fn a_clash() -> (UnsavedEdit, String) {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let theirs = edited(&edited(READ, 1, "2"), 8, "NINE");
    assert!(edit.read_now(&theirs).is_nothing());
    assert_eq!(edit.state(), State::Blocked(Blocked::Clash));
    (edit, theirs)
}

/// The edit becomes the worktree's text only once what puts it in the lines lands, so a save asked for meanwhile
/// sends nothing, rather than what was dropped.
#[test]
fn the_worktree_s_text_chosen_in_a_clash_is_taken_once_it_lands() {
    let (mut edit, theirs) = a_clash();
    let taking = held(edit.choose(Choice::DropMine));
    assert_eq!(edit.texts().1, edited(READ, 1, "TWO"), "not till it lands");
    let steps = edit.save();
    assert!(follow(&mut edit, steps).is_nothing());

    let landed = edit.merged(taking.made());

    assert!(landed.put_in && follow(&mut edit, landed.then).is_nothing());
    assert_eq!(edit.texts(), (theirs.as_str(), theirs.as_str()));
    assert_eq!(edit.state(), State::Saved);
}

/// The connection went with the save out, and the save was written after all. Discarding puts the text last read back
/// in the lines, but not in the worktree, which keeps what was written, so the next read shows it again, as it would an
/// agent's change, with nothing to save.
#[test]
fn a_save_written_despite_a_disconnect_comes_back_with_the_next_read_after_discarding() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, Err(rrpc::Error::Disconnected.into())).is_nothing());
    let discarded = edit.choose(Choice::DropMine);
    assert_eq!(follow(&mut edit, discarded).put_in, [READ]);

    let written = edited(READ, 1, "TWO");
    assert_eq!(edit.read_now(&written).put_in, [written.as_str()]);

    assert_eq!(edit.state(), State::Saved);
}

/// Typed back to the text last read, there's nothing to keep over the agent's change, so the clash goes, and the lines
/// show the file as it is.
#[test]
fn a_clash_with_nothing_typed_left_puts_in_the_worktree_s_text() {
    let (mut edit, theirs) = a_clash();

    let undone = edit.type_in(READ);

    assert_eq!(undone.put_in, [theirs.as_str()]);
    assert_eq!(edit.state(), State::Saved);
}

/// What was typed between the choice and its landing goes too, as chosen.
#[test]
fn what_s_typed_before_the_worktree_s_text_lands_goes_with_the_rest() {
    let (mut edit, theirs) = a_clash();
    let taking = held(edit.choose(Choice::DropMine));
    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());

    let landed = edit.merged(taking.made());

    assert!(!landed.put_in);
    assert_eq!(follow(&mut edit, landed.then).put_in, [theirs.as_str()]);
}

/// A choice made while a read's merge is being made drops it, so the edit says it took no read, and what it knows of
/// the file is still the text it chose from.
#[test]
fn a_read_whose_merge_a_choice_drops_isn_t_taken_in() {
    let (mut edit, theirs) = a_clash();
    let newer = edited(&theirs, 9, "TEN");
    let ticket = edit.ask_to_read();
    let merging = held(edit.read(ticket, Read::Text(newer.into(), None)));

    assert_eq!(edit.merging(), Some((ticket, &ReadIn { version: None })));
    let choosing = edit.choose(Choice::DropMine);
    assert_eq!(edit.merging(), None);
    let done = follow(&mut edit, choosing);
    let landed = edit.merged(merging.made());

    assert_eq!(done.put_in, [theirs.as_str()]);
    assert_eq!((landed.put_in, landed.read), (false, None));
}

/// A read's merge that lands says the edit took in that read, with its version, whether it merged or clashed, and the
/// edit says the version of the read it's merging meanwhile.
#[test]
fn a_read_s_merge_that_lands_says_it_took_the_read_in() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    for theirs in [edited(READ, 8, "NINE"), edited(READ, 1, "2")] {
        let version = Some(FileVersion::of(theirs.as_bytes()));
        let ticket = edit.ask_to_read();
        let merging = held(edit.read(ticket, Read::Text(theirs.into(), version.clone())));
        assert_eq!(edit.merging(), Some((ticket, &ReadIn { version: version.clone() })));

        assert_eq!(edit.merged(merging.made()).read, Some(ReadIn { version }));
        assert_eq!(edit.merging(), None, "once it's landed");
    }
    assert_eq!(edit.state(), State::Blocked(Blocked::Clash), "the second clashed");
}

/// The file changed again while the choice was made, so it's the newer text that's taken.
#[test]
fn a_read_while_the_worktree_s_text_is_taken_takes_the_newer_text() {
    let (mut edit, theirs) = a_clash();
    let taking = held(edit.choose(Choice::DropMine));
    let newer = edited(&theirs, 9, "TEN");

    let done = edit.read_now(&newer);

    assert_eq!(done.put_in, [newer.as_str()]);
    assert!(!edit.merged(taking.made()).put_in);
    assert_eq!(edit.texts(), (newer.as_str(), newer.as_str()));
}

/// What's typed wins where it clashes, and the agent's other lines stay, shown in the lines and saved.
#[test]
fn mine_chosen_in_a_clash_is_kept_over_the_worktree_s_text_with_its_other_lines() {
    let (mut edit, theirs) = a_clash();

    let steps = edit.choose(Choice::SaveMine);
    let done = follow(&mut edit, steps);

    let kept = edited(&theirs, 1, "TWO");
    assert_eq!(done.put_in, [kept.as_str()]);
    let save = done.save();
    assert_eq!(save.request.made_from, TextHash::of(&theirs));
    assert_eq!(applied(&save, &theirs), Applied::AsMade(kept));
    assert_eq!(edit.state(), State::Saving);
}

#[test]
fn trying_again_after_a_failure_saves_what_s_typed_and_so_does_cmd_s() {
    for again in [UnsavedEdit::save, |edit: &mut UnsavedEdit| edit.choose(Choice::SaveMine)] {
        let (mut edit, first) = saving_two();
        assert!(edit.reply(&first, read_only()).is_nothing());

        let steps = again(&mut edit);
        let second = follow(&mut edit, steps).save();

        assert_eq!(second.request.patch, first.request.patch);
        assert_eq!(edit.state(), State::Saving);
        assert!(edit.reply(&second, Ok(FilePatched::Applied { version: None })).is_nothing());
        assert_eq!(edit.state(), State::Saved);
    }
}

#[test]
fn discarding_after_a_failure_puts_the_text_read_back() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, read_only()).is_nothing());

    let steps = edit.choose(Choice::DropMine);
    let done = follow(&mut edit, steps);

    assert_eq!(done.put_in, [READ]);
    assert_eq!(edit.state(), State::Saved);
    assert_eq!(edit.texts(), (READ, READ));
}

#[test]
fn typing_back_to_the_text_read_leaves_nothing_a_failure_blocks() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, read_only()).is_nothing());

    assert!(edit.type_in(READ).is_nothing());

    assert_eq!(edit.state(), State::Saved);
}

/// A click on a bar that's gone, or the other bar's choice, changes nothing.
#[test]
fn a_choice_with_nothing_blocking_changes_nothing() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());

    for choice in [Choice::SaveMine, Choice::DropMine] {
        let steps = edit.choose(choice);
        assert!(follow(&mut edit, steps).is_nothing());
    }
    assert_eq!(edit.state(), State::NotSaved);
}
