//! Quitting.

use protocol::client::ClientRequest;
use protocol::model::FilePatched;
use tokio::runtime::Handle;

use super::support::{READ, edited, follow, held, read_only, saving_two};
use crate::Hub;
use crate::client::queries::control_pipe;
use crate::runtime::AppTasks;
use crate::unsaved_edit::{Read, State, Step, UnsavedEdit};

#[test]
fn quitting_hears_at_once_with_nothing_to_save_or_with_what_can_t_be_saved() {
    let mut nothing = UnsavedEdit::new(READ);
    let steps = nothing.finish();
    assert!(follow(&mut nothing, steps).is_nothing() && !nothing.save_pending());

    let (mut failed, save) = saving_two();
    assert!(failed.reply(&save, read_only()).is_nothing());
    let steps = failed.finish();
    assert!(follow(&mut failed, steps).is_nothing() && !failed.save_pending());
}

#[tokio::test]
async fn quit_sees_the_save_before_first_poll_even_if_the_editor_closes_and_the_hub_reconnects() {
    let (first, original) = control_pipe("desktop");
    let (next, replacement) = control_pipe("desktop");
    let hub = Hub::caught_up_on(&first);
    let tasks = AppTasks::new(Handle::current());
    let mut edit = UnsavedEdit::new(READ);
    assert!(edit.type_in("new").is_nothing());
    let Some(Step::Save(save)) = edit.finish().into_iter().next() else { panic!("expected a save") };

    drop(edit.submit(save, &tasks, &hub, "w".into(), "file".into()).unwrap());
    drop(edit);
    hub.carry_on_to(&next);
    let patch = |r: &ClientRequest| matches!(r, ClientRequest::WorkspaceFilePatch(_));
    assert!(!original.try_iter().any(|r| patch(&r)));
    assert!(!tasks.is_empty());
    assert!(hub.commands().finished().try_recv().is_ok());

    waiting::task::for_signal("the original save", tasks.wait()).await;
    assert_eq!(original.try_iter().filter(patch).count(), 1);
    assert_eq!(replacement.try_iter().filter(patch).count(), 0);
}

#[test]
fn quitting_waits_for_new_typing_or_an_undo_behind_the_first_save() {
    for text in [edited(READ, 1, "TWO!"), READ.into()] {
        let (mut edit, first) = saving_two();
        assert!(edit.type_in(&text).is_nothing());
        let steps = edit.finish();
        assert!(follow(&mut edit, steps).is_nothing());

        let second = edit.reply(&first, Ok(FilePatched::Applied { version: None })).save();
        assert!(edit.save_pending());
        assert!(edit.reply(&second, Ok(FilePatched::Applied { version: None })).is_nothing());
        assert!(!edit.save_pending());
        assert_eq!(edit.state(), State::Saved);
        assert_eq!(edit.texts().0, text);
    }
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
    assert!(!edit.save_pending());
}
