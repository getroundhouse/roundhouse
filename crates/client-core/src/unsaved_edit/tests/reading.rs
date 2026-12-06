//! A text of the file read, or word that it isn't text now, and the merge each text makes.

use patching::{Applied, NotApplied, Patch};
use protocol::model::FilePatched;

use super::support::{READ, applied, edited, follow, held, read_only, saving_two};
use crate::unsaved_edit::{Blocked, Read, State, UnsavedEdit};

#[test]
fn a_newer_text_takes_what_s_typed_where_an_agent_changed_other_lines() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());

    let done = edit.read_now(&edited(READ, 8, "NINE"));

    let both = edited(&edited(READ, 8, "NINE"), 1, "TWO");
    assert_eq!(done.put_in, [both.as_str()]);
    assert_eq!(edit.texts(), (edited(READ, 8, "NINE").as_str(), both.as_str()));
    assert_eq!(edit.state(), State::NotSaved);
}

/// The app merges over the text it read, so only the same line clashes, not one the worker's context would reach.
#[test]
fn an_agent_s_change_to_the_next_line_merges_and_one_to_the_same_line_clashes() {
    let typed = edited(READ, 4, "FIVE");
    let mut next = UnsavedEdit::new(READ);
    assert!(next.type_in(&typed).is_nothing());
    let mut same = UnsavedEdit::new(READ);
    assert!(same.type_in(&typed).is_nothing());

    let merged = next.read_now(&edited(READ, 5, "SIX"));
    let clashed = same.read_now(&edited(READ, 4, "5"));

    assert_eq!(merged.put_in, [edited(&typed, 5, "SIX")]);
    assert_eq!(next.state(), State::NotSaved);
    assert!(clashed.is_nothing());
    assert_eq!(same.state(), State::Blocked(Blocked::Clash));
}

/// A read asked for after a save that wasn't applied found the connection gone. The save that waited for it goes out,
/// and says why it can't be made, rather than wait for a read that won't come.
#[test]
fn a_read_that_failed_lets_the_save_waiting_for_it_go_and_say_why() {
    let (mut edit, save) = saving_two();
    let ticket = edit.reply(&save, Ok(FilePatched::NotApplied)).read();

    let steps = edit.read(ticket, Read::Failed);
    let again = follow(&mut edit, steps).save();
    assert!(edit.reply(&again, Err(crate::ClientError::Disconnected)).is_nothing());

    assert_eq!(edit.state(), State::Blocked(Blocked::Failed("Couldn't save: the connection to the hub was lost")));
}

/// The read a refused save waits for finds the file isn't text, so the save says why rather than go again from the text
/// it was refused for, which would be refused again.
#[test]
fn a_read_that_finds_no_text_fails_the_save_waiting_for_it() {
    let (mut edit, save) = saving_two();
    let ticket = edit.reply(&save, Ok(FilePatched::NotApplied)).read();

    let done = edit.read_as(ticket, None);

    assert!(done.saves.is_empty(), "not sent again: {done:?}");
    assert_eq!(edit.state(), State::Blocked(Blocked::Failed("Couldn't save: a.txt isn't text")));
}

/// Tickets are given out across every edit, so a read asked for by the lines before these is older than anything
/// these know.
#[test]
fn a_read_asked_for_by_another_edit_is_passed_over() {
    let mut before = UnsavedEdit::new(READ);
    let theirs = before.ask_to_read();
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());

    assert!(edit.read_as(theirs, Some(&edited(READ, 8, "NINE"))).is_nothing());
}

/// What's typed stays, nothing's saved until the person chooses, and the agent's change undone takes the clash away.
#[test]
fn a_newer_text_that_changed_the_same_line_blocks_the_edit_as_a_clash() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());

    assert!(edit.read_now(&edited(READ, 1, "2")).is_nothing());

    assert_eq!(edit.texts(), (READ, edited(READ, 1, "TWO").as_str()));
    assert_eq!(edit.state(), State::Blocked(Blocked::Clash));
    let steps = edit.save();
    assert!(follow(&mut edit, steps).is_nothing(), "not until the person chooses");
    assert!(edit.read_now(&edited(READ, 1, "2")).is_nothing(), "as long as the file clashes");
    assert_eq!(edit.read_now(READ).put_in, [edited(READ, 1, "TWO")]);
    assert_eq!(edit.state(), State::NotSaved);
}

/// An agent's change made the lines the person changed as the edit leaves them, a line below, so the worker can't
/// tell where the save goes. The app merges the two over the text it read, which can, and saves again.
#[test]
fn an_agent_s_change_that_looks_like_the_edit_merges_and_saves_again() {
    let read = "c\na\nc\nc\nc\nc\nc\na\na\na\na\na\n";
    let theirs = "c\na\nc\nz\nc\nc\nc\na\na\na\na\na\n";
    let mut edit = UnsavedEdit::new(read);
    assert!(edit.type_in(&read.replacen('a', "z", 1)).is_nothing());
    let steps = edit.keyboard_left();
    let save = follow(&mut edit, steps).save();

    let worker = Patch::read(&save.patch).unwrap().apply(theirs, &save.made_from);
    let ticket = edit.reply(&save, Ok(FilePatched::NotApplied)).read();

    assert_eq!(worker, Err(NotApplied::Conflict));
    let both = "c\nz\nc\nz\nc\nc\nc\na\na\na\na\na\n";
    let again = edit.read_as(ticket, Some(theirs));
    assert_eq!(again.put_in, [both]);
    assert_eq!(applied(&again.save(), theirs), Applied::AsMade(both.to_string()));
}

/// Read before the worker wrote the save and answered after its reply, or answered after a later read, the text is
/// older than what's known: taken, it would undo the save in the edit, or clash with what's typed since.
#[test]
fn a_read_older_than_what_s_known_of_the_file_is_passed_over() {
    let mut edit = UnsavedEdit::new(READ);
    let before_the_save = edit.ask_to_read();
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let steps = edit.keyboard_left();
    let save = follow(&mut edit, steps).save();
    assert!(edit.reply(&save, Ok(FilePatched::Applied { version: None })).is_nothing());
    let (earlier, later) = (edit.ask_to_read(), edit.ask_to_read());

    let both = edited(&edited(READ, 8, "NINE"), 1, "TWO");

    assert!(edit.read_as(before_the_save, Some(READ)).is_nothing());
    assert_eq!(edit.read_as(later, Some(&both)).put_in, [both.as_str()]);
    assert!(edit.read_as(earlier, Some(READ)).is_nothing());

    assert_eq!(edit.texts(), (both.as_str(), both.as_str()));
}

/// The merge was made from the lines as they were, and taken, it would lose what was typed since.
#[test]
fn a_merge_made_while_the_person_typed_is_made_again_from_what_they_typed() {
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let ticket = edit.ask_to_read();
    let merging = held(edit.read(ticket, Read::Text(edited(READ, 8, "NINE").into(), None)));

    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());
    let landed = edit.merged(merging.made());
    assert!(!landed.put_in);
    let again = follow(&mut edit, landed.then);

    assert_eq!(again.put_in, [edited(&edited(READ, 8, "NINE"), 1, "TWO!")]);
}

#[test]
fn a_merge_overtaken_by_a_newer_read_is_passed_over() {
    let mut edit = UnsavedEdit::new(READ);
    let (first, second) = (edit.ask_to_read(), edit.ask_to_read());
    let older = held(edit.read(first, Read::Text(edited(READ, 8, "NINE").into(), None)));

    let newer = edit.read_as(second, Some(&edited(READ, 9, "TEN")));
    let landed = edit.merged(older.made());

    assert_eq!(newer.put_in, [edited(READ, 9, "TEN")]);
    assert!(!landed.put_in && follow(&mut edit, landed.then).is_nothing());
    assert_eq!(edit.texts().1, edited(READ, 9, "TEN"));
}

/// Answered while the newer read's merge is being made, the older text would take its place.
#[test]
fn a_read_older_than_one_being_merged_is_passed_over() {
    let mut edit = UnsavedEdit::new(READ);
    let (first, second) = (edit.ask_to_read(), edit.ask_to_read());
    let newer = held(edit.read(second, Read::Text(edited(READ, 9, "TEN").into(), None)));

    assert!(edit.read_as(first, Some(&edited(READ, 8, "NINE"))).is_nothing());
    let landed = edit.merged(newer.made());

    assert!(landed.put_in);
    assert_eq!(edit.texts().1, edited(READ, 9, "TEN"));
}

/// The file's gone, or is too big, or an image now. With nothing typed the lines go for what the read says. With
/// something typed they stay, and the save that follows says why it fails.
#[test]
fn a_read_that_isn_t_text_lets_the_lines_go_only_if_nothing_typed_is_lost() {
    let mut nothing_typed = UnsavedEdit::new(READ);
    assert!(nothing_typed.ask_to_read() < nothing_typed.ask_to_read());
    let ticket = nothing_typed.ask_to_read();
    assert!(nothing_typed.read_as(ticket, None).lets_go());

    let mut saving = UnsavedEdit::new(READ);
    let asked = saving.ask_to_read();
    assert!(saving.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let steps = saving.keyboard_left();
    let save = follow(&mut saving, steps).save();
    assert!(saving.read_as(asked, None).is_nothing(), "waits for the save's reply");

    let mut typed = UnsavedEdit::new(READ);
    assert!(typed.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let ticket = typed.ask_to_read();
    assert!(typed.read_as(ticket, None).is_nothing());
    let steps = typed.keyboard_left();
    let save_typed = follow(&mut typed, steps).save();
    assert!(typed.reply(&save_typed, read_only()).is_nothing());

    assert_eq!(typed.state(), State::Blocked(Blocked::Failed("Couldn't save: a.txt is read-only")));
    assert_eq!(typed.texts().1, edited(READ, 1, "TWO"));
    drop((save, saving));
}

/// The connection went with the save out, which was written, as the file read once it's back says, so nothing's left
/// to save, and nothing blocks.
#[test]
fn a_failure_stops_blocking_once_the_file_read_holds_what_was_typed() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, Err(crate::ClientError::Disconnected)).is_nothing());

    edit.read_now(&edited(READ, 1, "TWO"));

    assert_eq!(edit.state(), State::Saved);
}

/// A clash says more than a failure: what's typed is now in the way of the agent's change too.
#[test]
fn a_clash_found_while_a_failure_blocks_takes_its_place() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, read_only()).is_nothing());

    assert!(edit.read_now(&edited(READ, 1, "2")).is_nothing());

    assert_eq!(edit.state(), State::Blocked(Blocked::Clash));
}
