//! Typing, asking to save, and each reply.

use patching::Applied;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, TextHash};

use super::support::{READ, applied, edited, follow, held, read_only, saving_two};
use crate::unsaved_edit::{Blocked, Read, State, UnsavedEdit};

#[test]
fn a_save_is_a_patch_against_the_text_read_and_once_applied_nothing_is_unsaved() {
    let (mut edit, save) = saving_two();
    assert_eq!(edit.state(), State::Saving);

    assert_eq!(save.request.made_from, TextHash::of(READ));
    assert_eq!(applied(&save, READ), Applied::AsMade(edited(READ, 1, "TWO")));
    assert!(edit.reply(&save, Ok(FilePatched::Applied { version: None })).is_nothing());
    assert_eq!(edit.state(), State::Saved);
    assert_eq!(edit.texts().0, edited(READ, 1, "TWO"));
    let steps = edit.keyboard_left();
    assert!(follow(&mut edit, steps).is_nothing(), "nothing left to save");
}

/// ⌘S and the keyboard leaving save only what changed, and typing back to the text read leaves nothing to save.
#[test]
fn nothing_is_saved_until_asked_and_nothing_is_sent_when_nothing_changed() {
    let mut edit = UnsavedEdit::new(READ);
    let steps = edit.save();
    assert!(follow(&mut edit, steps).is_nothing());

    assert!(edit.type_in("one\n").is_nothing());
    assert_eq!(edit.state(), State::NotSaved);
    assert!(edit.type_in(READ).is_nothing());
    let steps = edit.keyboard_left();

    assert!(follow(&mut edit, steps).is_nothing());
    assert_eq!(edit.state(), State::Saved);
}

#[test]
fn one_save_is_out_at_a_time_and_what_s_typed_and_asked_for_meanwhile_is_saved_after_it() {
    let (mut edit, first) = saving_two();
    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());
    let steps = edit.save();
    assert!(follow(&mut edit, steps).is_nothing(), "not while the first is out");
    assert_eq!(edit.state(), State::Saving);

    let second = edit.reply(&first, Ok(FilePatched::Applied { version: None })).save();

    assert_eq!(second.request.made_from, TextHash::of(&edited(READ, 1, "TWO")));
    assert_eq!(applied(&second, &edited(READ, 1, "TWO")), Applied::AsMade(edited(READ, 1, "TWO!")));
}

/// The file holds more than was sent, so a save asked for meanwhile waits for the read that takes it in, rather than
/// being made from the text before and not applied.
#[test]
fn a_save_applied_over_an_agent_s_change_reads_the_file_again_before_saving_more() {
    let (mut edit, save) = saving_two();
    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());
    let steps = edit.save();
    assert!(follow(&mut edit, steps).is_nothing());

    let after = edit.reply(&save, Ok(FilePatched::AppliedOverChanges));
    assert!(after.saves.is_empty(), "waits for the read");
    let theirs = edited(&edited(READ, 1, "TWO"), 8, "NINE");
    let next = edit.read_as(after.read(), Some(&theirs)).save();

    assert_eq!(next.request.made_from, TextHash::of(&theirs));
    assert_eq!(applied(&next, &theirs), Applied::AsMade(edited(&theirs, 1, "TWO!")));
}

#[test]
fn quit_during_recovery_waits_for_both_the_read_and_the_merge_before_retrying() {
    let (mut edit, save) = saving_two();

    let ticket = edit.reply(&save, Ok(FilePatched::NotApplied)).read();
    assert_eq!(edit.state(), State::NotSaved);
    assert!(edit.finish().into_iter().next().is_none() && edit.save_pending());
    let theirs = edited(READ, 8, "NINE");
    let merge = held(edit.read(ticket, Read::Text(theirs.clone().into(), None)));
    assert!(edit.finish().into_iter().next().is_none() && edit.save_pending());
    let landed = edit.merged(merge.made());
    assert!(landed.put_in);
    let again = follow(&mut edit, landed.then);
    assert_eq!(edit.texts().1, edited(&theirs, 1, "TWO"));
    assert_eq!(applied(&again.save(), &theirs), Applied::AsMade(edited(&theirs, 1, "TWO")));
}

#[test]
fn a_late_write_preserves_newer_typing_and_waits_for_an_explicit_save() {
    let worker = ApiError::new(ErrorCode::Worker, "the worker didn't answer within 30s");
    for (reply, why) in [
        (Ok(FilePatched::Unknown), "The hub couldn't confirm whether the file was saved."),
        (Err(crate::ClientError::Rpc(rrpc::Error::Timeout)), "Tried to save, but the hub didn't respond."),
        (Err(worker.into()), "Couldn't save: the worker didn't answer within 30s"),
        (Err(std::io::Error::other("stream reset").into()), "Tried to save, but the hub didn't respond."),
    ] {
        let (mut edit, save) = saving_two();
        let newer = edited(READ, 1, "TWO!");
        assert!(edit.type_in(&newer).is_nothing());
        let steps = edit.save();
        assert!(follow(&mut edit, steps).is_nothing());

        let ticket = edit.reply(&save, reply).read();
        assert!(edit.read_as(ticket, Some(READ)).saves.is_empty());
        let written = edited(READ, 1, "TWO");
        assert!(edit.read_now(&written).saves.is_empty());
        assert_eq!(edit.texts(), (written.as_str(), newer.as_str()));
        assert_eq!(edit.state(), State::Blocked(Blocked::Failed(why)));
        let steps = edit.finish();
        assert!(follow(&mut edit, steps).is_nothing());

        let steps = edit.save();
        assert_eq!(follow(&mut edit, steps).save().request.made_from, TextHash::of(&written));
    }
}

/// It says why, and nothing is saved by itself until the person chooses.
#[test]
fn a_save_that_fails_blocks_the_edit_with_why() {
    let cases = [
        (read_only(), "Couldn't save: a.txt is read-only"),
        (Err(rrpc::Error::Disconnected.into()), "Tried to save, but the hub didn't respond."),
    ];

    for (reply, said) in cases {
        let (mut edit, save) = saving_two();
        assert!(edit.reply(&save, reply).is_nothing());
        assert_eq!(edit.state(), State::Blocked(Blocked::Failed(said)));

        assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());
        let steps = edit.keyboard_left();

        assert!(follow(&mut edit, steps).is_nothing());
        assert_eq!(edit.state(), State::Blocked(Blocked::Failed(said)));
    }
}

#[test]
fn a_reply_to_a_save_that_isn_t_out_is_passed_over() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, Ok(FilePatched::Applied { version: None })).is_nothing());
    assert!(edit.type_in(&edited(READ, 1, "TWO!")).is_nothing());

    assert!(edit.reply(&save, Ok(FilePatched::NotApplied)).is_nothing());

    assert_eq!(edit.state(), State::NotSaved);
}

/// An agent put the file back as it was after a save, as `git checkout` would. The lines take it in, and what's typed
/// next is saved over it, rather than the lines keeping the text saved and every save after going nowhere.
#[test]
fn a_file_put_back_after_a_save_is_taken_in_and_saved_over() {
    let (mut edit, save) = saving_two();
    assert!(edit.reply(&save, Ok(FilePatched::Applied { version: None })).is_nothing());

    let back = edit.read_now(READ);
    assert!(edit.type_in(&edited(READ, 2, "THREE")).is_nothing());
    let steps = edit.save();
    let next = follow(&mut edit, steps).save();

    assert_eq!(back.put_in, [READ]);
    assert_eq!(applied(&next, READ), Applied::AsMade(edited(READ, 2, "THREE")));
}

/// Told the file changed while a save is out, as the summary of what the save wrote can come before its reply, the
/// edit reads it once, after the reply, rather than now and again then, and after a reply that says the save failed
/// too.
#[test]
fn a_file_changed_while_a_save_is_out_is_read_once_after_the_reply() {
    let (mut edit, save) = saving_two();
    let (mut failing, failed) = saving_two();

    let (meanwhile, failing_meanwhile) = (edit.read_again(), failing.read_again());

    assert!(follow(&mut edit, meanwhile).is_nothing());
    assert!(follow(&mut failing, failing_meanwhile).is_nothing());
    let ticket = edit.reply(&save, Ok(FilePatched::Applied { version: None })).read();
    assert!(edit.read_as(ticket, Some(&edited(READ, 1, "TWO"))).saves.is_empty());
    assert_eq!(edit.state(), State::Saved);
    assert_eq!(failing.reply(&failed, read_only()).reads.len(), 1);
}

/// Read while the save was out, the file could be from before its write, so it's read again after the reply. The text
/// read then is what was saved, and the edit stands saved, with more typed saved from it.
#[test]
fn a_read_answered_while_a_save_is_out_is_read_again_and_an_unchanged_file_leaves_the_edit_saved() {
    let mut edit = UnsavedEdit::new(READ);
    let before = edit.ask_to_read();
    assert!(edit.type_in(&edited(READ, 1, "TWO")).is_nothing());
    let steps = edit.keyboard_left();
    let save = follow(&mut edit, steps).save();

    assert!(edit.read_as(before, Some(&edited(READ, 8, "NINE"))).is_nothing());
    let ticket = edit.reply(&save, Ok(FilePatched::Applied { version: None })).read();
    let unchanged = edit.read_as(ticket, Some(&edited(READ, 1, "TWO")));
    assert_eq!(edit.state(), State::Saved);
    assert!(edit.type_in(&edited(&edited(READ, 1, "TWO"), 2, "THREE")).is_nothing());
    let steps = edit.save();

    assert_eq!(unchanged.put_in, [edited(READ, 1, "TWO")]);
    assert_eq!(follow(&mut edit, steps).save().request.made_from, TextHash::of(&edited(READ, 1, "TWO")));
}
