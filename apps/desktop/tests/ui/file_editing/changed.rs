//! The file read again as the hub's summary of the workspace's changes says what's at its path changed, as a write by
//! an agent does, and not for a save from the app, whose reply says what it wrote.

#![cfg(test)]

use gpui_kit::{AppContext as _, Pixels, Point, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, CommitId, FileVersion, Observed, WorkspaceId};
use spec_link::spec;

use super::editing::{BASE, Editing, PATH, blocked_says, editing, numbered, says};
use crate::all_files::{shown_text, viewer};
use crate::support::Ui;

/// What a summary lists, as each path and the text it holds.
type Listed<'a> = &'a [(&'static str, &'a str)];

/// It's read as it comes into the summary, gets another version and leaves it, as a file changed back to what the base
/// has does, and not as another file changes. Each read keeps where it's scrolled to.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes")]
fn the_file_is_read_again_only_as_the_summary_changes_what_s_at_its_path(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(200));
    e.ui.scroll("file-lines", ScrollDelta::Pixels(point(px(0.), px(-1000.))));
    let place = scrolled(&e);
    assert!(place.y < px(0.), "scrolled down");
    let written = |n: usize| numbered(200).replace("line 150\n", &format!("line 150 written {n}\n"));
    let (first, second) = (written(1), written(2));
    let steps: [(&str, Listed<'_>, bool); 4] = [
        (&first, &[(PATH, &first)], true),
        // Summarized as it was before the second write, as one that's paced lags behind.
        (&second, &[(PATH, &first), ("b.txt", "one")], false),
        (&second, &[(PATH, &second), ("b.txt", "one")], true),
        (&numbered(200), &[("b.txt", "one")], true),
    ];
    let mut shown = numbered(200);

    for (text, listed, read) in steps {
        let reads = e.reads();
        e.texts.write(PATH, text);
        e.summarized(listed);

        if read {
            shown = text.to_string();
            e.ui.wait("the file read again", |ui| shown_text(ui).as_deref() == Some(shown.as_str()));
        }
        assert_eq!(e.reads(), reads + usize::from(read), "{listed:?}");
        assert_eq!(e.shown(), shown, "{listed:?}");
        assert_eq!(scrolled(&e), place, "{listed:?}");
    }
}

/// Every file that's as the base has it changes as the base moves, as by a rebase or a pull, though none is listed.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes")]
fn a_file_the_summary_doesn_t_list_is_read_again_as_the_base_moves(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let showing = e.showing.clone();
    e.summarized_in(&showing, "1111111", &[("b.txt", "one")]);
    let reads = e.reads();

    e.texts.write(PATH, &numbered(4));
    e.summarized_in(&showing, "2222222", &[("b.txt", "one")]);

    e.ui.wait("the base's", |ui| shown_text(ui).as_deref() == Some(numbered(4).as_str()));
    assert_eq!(e.reads(), reads + 1);
}

fn scrolled(e: &Editing<'_>) -> Point<Pixels> {
    let viewer = viewer(&e.ui);
    e.ui.cx.read_entity(&viewer, |v, cx| v.lines_shown(cx).unwrap().read(cx).scrolled(cx))
}

/// A save's reply gives the version of what it wrote, so the summary after it costs no read, even while another save
/// is out or more is typed.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_save_from_the_app_costs_no_read(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(10));
    let first = numbered(10).replace("line 1\n", "line 1A\n");
    let second = first.replace("line 2\n", "line 2B\n");
    let third = second.replace("line 3\n", "line 3C\n");
    let reads = e.reads();
    e.type_at_the_end_of(1, "A");
    e.ui.press("secondary-s");
    e.wait_for_the_save("the first save", &first);

    // The first save's summary comes while the second is out, and the second's after its reply.
    e.type_at_the_end_of(2, "B");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the second save on its way", |ui| says(ui) == Some("Saving…"));
    e.summarized(&[(PATH, &first)]);
    e.held.let_go();
    e.wait_for_the_save("the second save", &second);
    e.summarized(&[(PATH, &second)]);

    assert_eq!((e.shown(), says(&mut e.ui)), (second.clone(), None));
    assert!(!e.ui.has("file-blocked"));

    // More is typed before the third save's summary comes.
    e.type_at_the_end_of(3, "C");
    e.ui.press("secondary-s");
    e.wait_for_the_save("the third save", &third);
    e.type_at_the_end_of(4, "D");
    e.summarized(&[(PATH, &third)]);

    assert_eq!(e.reads(), reads);
    assert_eq!((e.shown(), says(&mut e.ui)), (third.replace("line 4\n", "line 4D\n"), Some("Not saved")));
    assert!(!e.ui.has("file-blocked"));
}

/// The file holds both changes, which the reply doesn't give, so it's read, and the summary after it costs nothing.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_save_over_an_agent_s_change_reads_the_file(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(5));
    let theirs = numbered(5).replace("line 5\n", "line five\n");
    let both = theirs.replace("line 1\n", "line 1A\n");
    e.texts.write(PATH, &theirs);
    let reads = e.reads();

    e.type_at_the_end_of(1, "A");
    e.ui.press("secondary-s");
    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(both.as_str()));
    e.summarized(&[(PATH, &both)]);

    assert_eq!((e.saved(), e.reads()), (both, reads + 1));
    assert_eq!(says(&mut e.ui), None);
}

/// Its reads and saves give no version, so the file is read as the summary's entry for it changes, a save from the app
/// too, and at a turn's end.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn with_a_worker_from_before_versions_the_file_is_read_as_its_entry_changes(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.texts.give_no_versions();
    e.agent_writes(&numbered(4));
    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(numbered(4).as_str()));
    let reads = e.reads();

    e.summarized(&[(PATH, &numbered(4)), ("b.txt", "one")]);
    assert_eq!(e.reads(), reads, "another file's change");
    e.type_at_the_end_of(1, "A");
    e.ui.press("secondary-s");
    let saved = numbered(4).replace("line 1\n", "line 1A\n");
    e.wait_for_the_save("the save", &saved);
    e.summarized(&[(PATH, &saved)]);
    assert_eq!(e.reads(), reads + 1, "the save's");
    e.read_again();

    assert_eq!(e.reads(), reads + 2, "the turn's end");
    assert_eq!((e.shown(), says(&mut e.ui)), (saved, None));
}

/// The read found the file emptied in the middle of an agent's write, which then ended as the summary says, so no
/// summary comes after it. The read's version isn't the summary's, so it's read once more.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes")]
fn a_read_in_the_middle_of_a_write_is_read_again(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let theirs = numbered(3).replace("line 1\n", "line one\n");
    e.texts.write(PATH, "");
    e.texts.write_after_the_next_read(PATH, &theirs);

    e.summarized(&[(PATH, &theirs)]);

    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(theirs.as_str()));
    assert_eq!(says(&mut e.ui), None);
    assert_eq!(blocked_says(&e.ui), None);
}

/// As with nothing typed, but what's typed clashes with the emptied file, until the file's read again and merges.
#[gpui_kit::test]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
fn a_read_in_the_middle_of_a_write_doesn_t_leave_what_s_typed_clashing(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(3, "X");
    let theirs = numbered(3).replace("line 1\n", "line one\n");
    e.texts.write(PATH, "");
    e.texts.write_after_the_next_read(PATH, &theirs);

    e.summarized(&[(PATH, &theirs)]);

    let both = theirs.replace("line 3\n", "line 3X\n");
    e.ui.wait("the agent's change, with what's typed", |ui| shown_text(ui).as_deref() == Some(both.as_str()));
    assert_eq!((blocked_says(&e.ui), says(&mut e.ui)), (None, Some("Not saved")));
    assert_eq!((e.saves_made(), e.saved()), (0, theirs));
}

/// A summary that comes while the file is being read is weighed as the read lands, rather than reading it alongside:
/// as it's first read, and as its lines show.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_summary_that_comes_while_the_file_is_read_reads_it_only_if_the_read_found_another_version(
    cx: &mut TestAppContext,
) {
    let mut e = editing(cx, &numbered(3));
    let viewer = viewer(&e.ui);
    let summary = |text: &str| Observed::Current { value: listing(text) };
    let path = Some(SharedString::from(PATH));
    let reads = e.reads();

    // Shown again from the start, with the summary that comes as it loads giving what it finds.
    e.texts.write(PATH, &numbered(4));
    e.ui.cx.update_entity(&viewer, |v, cx| {
        v.show(None, None, cx);
        v.show(path.clone(), None, cx);
        v.take_summary(Some(&summary(&numbered(4))), cx);
    });
    e.ui.wait("the file", |ui| shown_text(ui).as_deref() == Some(numbered(4).as_str()));
    assert_eq!(e.reads(), reads + 1, "while loading");

    // A second summary while the first's read is out, which finds the file as the second gives it.
    e.texts.write(PATH, &numbered(6));
    e.ui.cx.update_entity(&viewer, |v, cx| {
        v.take_summary(Some(&summary(&numbered(5))), cx);
        v.take_summary(Some(&summary(&numbered(6))), cx);
    });
    e.ui.wait("the second summary's", |ui| shown_text(ui).as_deref() == Some(numbered(6).as_str()));
    assert_eq!(e.reads(), reads + 2, "while the lines show");

    // And as the first gave it.
    e.texts.write(PATH, &numbered(7));
    e.texts.write_after_the_next_read(PATH, &numbered(8));
    e.ui.cx.update_entity(&viewer, |v, cx| {
        v.take_summary(Some(&summary(&numbered(7))), cx);
        v.take_summary(Some(&summary(&numbered(8))), cx);
    });
    e.ui.wait("the second summary's", |ui| shown_text(ui).as_deref() == Some(numbered(8).as_str()));
    assert_eq!(e.reads(), reads + 4, "read once more");
}

/// Nothing reads the file while the chat covers it, however often it changes, and coming in front reads it once.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_file_behind_the_chat_is_read_once_as_its_tab_comes_in_front(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.ui.press("ctrl-tab");
    let reads = e.reads();

    e.agent_writes(&numbered(4));
    e.agent_writes(&numbered(5));
    assert_eq!(e.reads(), reads);
    e.ui.click("show-file-tab");

    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(numbered(5).as_str()));
    assert_eq!(e.reads(), reads + 1);
}

/// A summary of the workspace's changes, as a worker lists `a.txt` holding `text`.
fn listing(text: &str) -> ChangeSummary {
    let file = ChangedFile {
        path: PATH.to_string(),
        from: None,
        status: ChangeStatus::Modified,
        lines: None,
        version: Some(FileVersion::of(text.as_bytes())),
        name_not_utf8: false,
    };
    ChangeSummary::new(CommitId::from(BASE), vec![file])
}

/// The summary says nothing of what's at the file's path while it isn't known, so a change then is read only once
/// one is.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_summary_that_isn_t_known_says_nothing_of_the_file(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.summarized(&[(PATH, &numbered(3))]);
    let reads = e.reads();

    e.not_known();
    e.texts.write(PATH, &numbered(4));
    assert_eq!(e.reads(), reads);
    e.summarized(&[(PATH, &numbered(4))]);

    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(numbered(4).as_str()));
    assert_eq!(e.reads(), reads + 1);
}

/// Only the workspace the window shows is followed closely enough to have its summary, so a file in another is read
/// only once that workspace shows again.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes", unconfirmed)]
fn a_file_in_a_workspace_that_isn_t_shown_is_read_once_it_shows(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let workspace = |id: &WorkspaceId| SharedString::from(format!("workspace-{id}"));
    let (showing, other) = (e.showing.clone(), e.other.clone());
    e.ui.click(workspace(&other));
    let followed = |ui: &mut Ui<'_>, id: &WorkspaceId| ui.view().records().workspace_changes(id).is_some();
    e.ui.wait("the other followed closely in its place", |ui| followed(ui, &other) && !followed(ui, &showing));
    let reads = e.reads();

    e.agent_writes(&numbered(4));
    // Taken in after the first, so once it's in the window's records, so is the first.
    e.summarized_in(&other, BASE, &[("b.txt", "one")]);

    assert_eq!(e.reads(), reads);
    e.ui.click(workspace(&showing));
    e.ui.wait("the agent's change", |ui| shown_text(ui).as_deref() == Some(numbered(4).as_str()));
    assert_eq!(e.reads(), reads + 1, "once");
}
