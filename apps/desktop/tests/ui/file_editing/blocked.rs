//! The bar over the lines while nothing typed can be saved, and what each of its choices does.

#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::ClientRequest;

use super::editing::{Editing, PATH, at, blocked_says, editing, numbered, says, where_it_is};
use super::read_again::a_clash;
use crate::all_files::shown_text;
use crate::support::click;

/// `a.txt`, read-only, typed in on its second line, and the save of that refused.
pub(super) fn refused(cx: &mut TestAppContext) -> (Editing<'_>, String) {
    let mut e = editing(cx, &numbered(3));
    e.texts.make_read_only(PATH);
    e.type_at_the_end_of(2, "x");
    e.ui.press("secondary-s");
    e.ui.wait("the refusal", |ui| blocked_says(ui).as_deref() == Some("Couldn't save: a.txt is read-only"));
    (e, numbered(3).replace("line 2\n", "line 2x\n"))
}

#[gpui_kit::test]
fn try_again_saves_what_s_typed_once_it_can_be(cx: &mut TestAppContext) {
    let (mut e, typed) = refused(cx);
    e.texts.remove(PATH);
    e.texts.write(PATH, &numbered(3));

    e.ui.click("try-again");

    e.wait_for_the_save("the save tried again", &typed);
    assert!(!e.ui.has("file-blocked"));
    assert_eq!(e.saves(), 2);
}

#[gpui_kit::test]
fn discard_puts_the_file_back_as_it_was_read(cx: &mut TestAppContext) {
    let (mut e, _) = refused(cx);

    e.ui.click("discard");

    e.ui.wait("the file as read", |ui| shown_text(ui).as_deref() == Some(numbered(3).as_str()));
    assert!(!e.ui.has("file-blocked"));
    assert_eq!(says(&mut e.ui), None);
    assert_eq!(e.saves_made(), 1, "only the one refused");
}

/// Neither the keyboard leaving, nor choosing a Markdown file's rendering, nor the window going behind, sends a save
/// while the bar waits for a choice.
#[gpui_kit::test]
fn nothing_is_saved_by_itself_while_a_save_failed(cx: &mut TestAppContext) {
    let (mut e, typed) = refused(cx);

    e.ui.click("sidebar-tab-changes");
    e.ui.send_to_back();
    e.ui.bring_to_front();

    assert_eq!(e.saves_made(), 1);
    assert_eq!(e.shown(), typed);
    assert!(e.ui.has("file-blocked"));
}

/// The worktree's version is chosen, and ⌘S pressed, in the same frame, before what puts it in the lines lands. The
/// save sends nothing, rather than what was dropped, and the file keeps the agent's text.
#[gpui_kit::test]
fn a_save_asked_for_as_the_worktree_s_version_is_chosen_sends_nothing(cx: &mut TestAppContext) {
    let (mut e, _, theirs) = a_clash(cx);

    e.ui.cx
        .update_window(e.ui.handle, |_, window, cx| {
            click(window, "use-the-worktree-s", cx);
            window.dispatch_action(Box::new(desktop::SaveFile), cx);
        })
        .unwrap();

    e.ui.wait("the worktree's", |ui| shown_text(ui).as_deref() == Some(theirs.as_str()));
    assert_eq!((e.saves_made(), e.saved()), (0, theirs));
    assert_eq!(says(&mut e.ui), None);
}

/// The agent put the file back as it was after a save, as `git checkout` would. The lines show it, and what's typed
/// next is saved over it.
#[gpui_kit::test]
fn a_file_put_back_after_a_save_is_shown_and_saved_over(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(5));
    e.type_at_the_end_of(2, "x");
    e.ui.press("secondary-s");
    e.wait_for_the_save("the first save", &numbered(5).replace("line 2\n", "line 2x\n"));

    e.texts.write(PATH, &numbered(5));
    e.read_again();
    e.ui.wait("the file put back", |ui| shown_text(ui).as_deref() == Some(numbered(5).as_str()));
    e.type_at_the_end_of(3, "y");
    e.ui.press("secondary-s");

    e.wait_for_the_save("the second save", &numbered(5).replace("line 3\n", "line 3y\n"));
}

#[gpui_kit::test]
fn a_new_device_does_not_inherit_the_old_devices_queued_save(cx: &mut TestAppContext) {
    let mut e = editing(cx, "one\ntwo\n");
    let first = e.hub.wire().hold(|r| matches!(r, ClientRequest::WorkspaceFilePatch(_)));
    e.type_at_the_end_of(1, "!");
    e.ui.press("secondary-s");
    e.ui.wait("the first patch", |_| first.held() == 1);
    e.type_at_the_end_of(2, "?");
    e.ui.press("secondary-s");

    // Change devices after the first write succeeds but before GPUI can act on its result.
    let tasks = e.ui.cx.read(desktop::app_tasks).unwrap();
    first.let_go();
    waiting::thread::wait("the first save to finish", || tasks.is_empty());
    assert_eq!(e.saved(), "one!\ntwo\n");
    let device = e.ui.view().hub().device().unwrap();
    let ready = e.ui.view().connect_directly(e.hub.connector_with_seven_as("other"));
    ready.recv_timeout(waiting::LIMIT).expect("the new device to catch up");
    assert_ne!(e.ui.view().hub().device().unwrap(), device);

    let message = "The connection changed before the file could be saved.";
    e.ui.wait("the queued save to stop", |ui| blocked_says(ui).is_some());
    assert_eq!(blocked_says(&e.ui).as_deref(), Some(message));
    assert_eq!(e.saves_made(), 1);
    assert_eq!(e.saved(), "one!\ntwo\n");
    assert_eq!(e.shown(), "one!\ntwo?\n");
    assert_eq!(where_it_is(&e.ui), at(PATH));

    e.ui.press("secondary-s");
    e.wait_for_the_save("the new device's explicit save", "one!\ntwo?\n");
    assert_eq!(e.saves(), 2);
}
