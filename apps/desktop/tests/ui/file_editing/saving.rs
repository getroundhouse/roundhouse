#![cfg(test)]

use desktop::file_diff::FileDiff;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::WorkspaceId;
use spec_link::spec;

use super::editing::{Editing, PATH, blocked_says, editing, numbered, says};
use crate::all_files::{browsing_on_a_fake_hub_with, rendered, show_all_files, shown_text, viewer};
use crate::file_lines::{lines, wait_for_the_keyboard_in_the_lines};
use crate::menus::{choose, enabled};
use crate::support::Ui;
use client_core::fake_hub::WorktreeTexts;

#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
#[spec(
    "files/editing.md",
    "the-file-s-bar-says-not-saved-at-its-end-while-what-s-typed-isn-t-saved-and-saving-while-a-save-is-on-its-way"
)]
fn what_s_typed_shows_and_cmd_s_saves_only_the_lines_typed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(20));
    assert!(e.ui.cx.read_entity(&lines(&e.ui), |lines, _| lines.is_editable()), "so it draws a caret");
    assert_eq!(says(&mut e.ui), None);

    e.type_at_the_end_of(10, "!");

    let typed = numbered(20).replace("line 10\n", "line 10!\n");
    assert_eq!(e.shown(), typed);
    assert_eq!(says(&mut e.ui), Some("Not saved"));
    assert_eq!(e.saves_made(), 0, "not saved until asked");
    e.ui.press("secondary-s");
    e.wait_for_the_save("the file to be saved", &typed);
    let patch = e.patch();
    assert!(patch.contains("-line 10\n+line 10!\n"), "{patch}");
    assert!(!patch.contains("line 1\n") && !patch.contains("line 20\n"), "only the lines around it: {patch}");
    assert_eq!(e.saves(), 1);
}

#[gpui_kit::test]
#[spec("files/editing.md", "what-s-typed-is-saved-on-s-and-as-the-keyboard-leaves-the-lines")]
fn nothing_is_sent_when_nothing_changed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));

    e.ui.press("secondary-s");
    e.type_at_the_end_of(2, "x");
    e.ui.press("backspace");
    e.ui.press("secondary-s");
    e.ui.send_to_back();
    e.ui.bring_to_front();

    assert_eq!(e.saves_made(), 0);
    assert_eq!(says(&mut e.ui), None);
}

/// Each way the keyboard leaves the lines saves what's typed, and the lines show it once they're back.
#[gpui_kit::test]
#[spec("files/editing.md", "what-s-typed-is-saved-on-s-and-as-the-keyboard-leaves-the-lines")]
fn the_keyboard_leaving_the_lines_saves(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(5));
    let showing = e.ui.view().selected().cloned().unwrap();
    let workspace = |id: &WorkspaceId| SharedString::from(format!("workspace-{id}"));
    let mut text = numbered(5);
    let mut typed = |e: &mut Editing<'_>, line: usize, how: &str| {
        e.type_at_the_end_of(line, how);
        text = text.replace(&format!("line {line}\n"), &format!("line {line}{how}\n"));
        text.clone()
    };

    let saved = typed(&mut e, 1, "window");
    e.ui.send_to_back();
    e.wait_for_the_save("a save as the window goes behind", &saved);
    e.ui.bring_to_front();

    let saved = typed(&mut e, 2, "workspace");
    let other = e.other.clone();
    e.ui.click(workspace(&other));
    e.wait_for_the_save("a save as another workspace shows", &saved);
    e.ui.click(workspace(&showing));
    e.ui.wait("the file", |ui| shown_text(ui).as_deref() == Some(saved.as_str()));
    wait_for_the_keyboard_in_the_lines(&mut e.ui);

    let saved = typed(&mut e, 3, "tab");
    e.ui.press("ctrl-tab");
    e.wait_for_the_save("a save as the chat's tab shows", &saved);
    e.ui.press("ctrl-tab");
    wait_for_the_keyboard_in_the_lines(&mut e.ui);

    let saved = typed(&mut e, 4, "click");
    e.ui.click("sidebar-tab-changes");
    e.wait_for_the_save("a save as a tab of the sidebar is clicked", &saved);
    show_all_files(&mut e.ui);
    e.ui.click("all-folder-src");
    e.ui.click(SharedString::from(format!("all-file-{PATH}")));
    wait_for_the_keyboard_in_the_lines(&mut e.ui);

    let saved = typed(&mut e, 5, "file");
    e.ui.click("all-file-src/lib.rs");
    e.wait_for_the_save("a save as another file opens", &saved);
    e.ui.wait("the other file", |ui| shown_text(ui).as_deref() == Some("mod app;\n"));

    assert_eq!(e.saves(), 5);
}

/// The reply to the first save is held, so the second waits for it, and saves what was typed meanwhile.
#[gpui_kit::test]
#[spec(
    "files/editing.md",
    "the-file-s-bar-says-not-saved-at-its-end-while-what-s-typed-isn-t-saved-and-saving-while-a-save-is-on-its-way"
)]
fn what_s_typed_while_a_save_is_on_its_way_is_saved_after_it(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(5));
    e.held.hold();
    e.type_at_the_end_of(1, "a");
    e.ui.press("secondary-s");
    let texts = e.texts.clone();
    e.ui.wait("the first save to be made", |_| texts.text(PATH).is_some_and(|text| text.contains("line 1a")));
    assert_eq!(says(&mut e.ui), Some("Saving…"));

    e.type_at_the_end_of(4, "b");
    e.ui.press("secondary-s");
    assert_eq!(e.saves(), 1, "the second waits for the first's reply");
    e.held.let_go();

    let both = numbered(5).replace("line 1\n", "line 1a\n").replace("line 4\n", "line 4b\n");
    e.wait_for_the_save("the second save", &both);
    assert_eq!(e.saves(), 2);
    assert_eq!(e.shown(), both);
}

/// Each save meets the file being written, so writes nothing, and the file is read again and saved again once for
/// each, until one holds still, rather than reading or saving more often.
#[gpui_kit::test]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
fn a_save_that_meets_the_file_being_written_reads_and_saves_again_once_each_time(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let reads = e.reads();
    e.texts.write_through_the_next_saves(PATH, 3);

    e.type_at_the_end_of(1, "A");
    e.ui.press("secondary-s");

    e.wait_for_the_save("the fourth save", &numbered(3).replace("line 1\n", "line 1A\n"));
    assert_eq!((e.saves_made(), e.reads()), (4, reads + 3));
}

/// A file written without pause has the saves stop after five in a row, and the bar say why, with what's typed kept.
#[gpui_kit::test]
#[spec("files/editing.md", "a-save-that-fails-leaves-what-s-typed-and-nothing-is-saved-until-the-person-chooses")]
fn saves_that_keep_meeting_the_file_being_written_stop_and_say_why(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.texts.write_through_the_next_saves(PATH, usize::MAX);

    e.type_at_the_end_of(1, "A");
    e.ui.press("secondary-s");

    let keeps_changing = Some("Couldn't save: the file keeps changing".to_string());
    e.ui.wait("the bar", |ui| blocked_says(ui) == keeps_changing);
    assert_eq!((e.saves_made(), e.saved()), (5, numbered(3)));
    assert_eq!(e.shown(), numbered(3).replace("line 1\n", "line 1A\n"));
}

/// What has the hub refuse a save.
type Refusal = fn(&WorktreeTexts);

/// Each refusal leaves what's typed, and the bar over the lines says why, rather than the window's top. ⌘S tries
/// again.
#[gpui_kit::test]
#[spec("files/editing.md", "a-save-that-fails-leaves-what-s-typed-and-nothing-is-saved-until-the-person-chooses")]
fn a_save_that_fails_leaves_what_s_typed_and_says_why(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let typed = numbered(3).replace("line 2\n", "line 2x\n");
    e.type_at_the_end_of(2, "x");
    let refusals: [(Refusal, &str); 3] = [
        (|texts| texts.make_read_only(PATH), "a.txt is read-only"),
        (|texts| texts.remove(PATH), "a.txt isn't there"),
        (
            |texts| texts.refuse_saves(ApiError::new(ErrorCode::Unsupported, "unknown request")),
            "this hub can't do that until it's updated",
        ),
    ];

    for (refuse, why) in refusals {
        e.texts.write(PATH, &numbered(3));
        refuse(&e.texts);
        e.ui.press("secondary-s");
        let said = format!("Couldn't save: {why}");
        e.ui.wait("the failure", |ui| blocked_says(ui).as_deref() == Some(said.as_str()));
        assert_eq!(e.shown(), typed);
        assert_eq!(says(&mut e.ui), Some("Not saved"), "{why}");
        assert_eq!(e.ui.view().error, None, "said on the bar, not at the window's top");
    }
}

/// The agent changed the next line, so the hub refuses the save, and the connection goes as the file is read again to
/// merge the two. The save goes on without the read, and fails for the connection.
#[gpui_kit::test]
#[spec("files/editing.md", "a-save-that-fails-leaves-what-s-typed-and-nothing-is-saved-until-the-person-chooses")]
fn a_save_whose_read_is_cut_off_fails_and_says_why(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(2, "x");
    e.texts.write(PATH, &numbered(3).replace("line 3\n", "three\n"));
    e.hangs_up.arm();

    e.ui.press("secondary-s");

    let said = "Couldn't save: the connection to the hub was lost";
    e.ui.wait("the failure", |ui| blocked_says(ui).as_deref() == Some(said));
    assert_eq!(e.shown(), numbered(3).replace("line 2\n", "line 2x\n"));
    e.list.let_go();
}

/// The agent changed the next line, so the hub refuses the save, and the worker doesn't answer the read made to merge
/// the two. The bar says it was the read that failed, so a save isn't taken to have been refused for the file.
#[gpui_kit::test]
#[spec("files/editing.md", "a-save-that-fails-leaves-what-s-typed-and-nothing-is-saved-until-the-person-chooses")]
fn a_save_whose_read_fails_says_the_read_failed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(2, "x");
    e.texts.write(PATH, &numbered(3).replace("line 3\n", "three\n"));
    e.texts.refuse_reads(ApiError::new(ErrorCode::Worker, "the worker didn't answer within 120s"));

    e.ui.press("secondary-s");

    let said = "Couldn't save: a.txt can't be read: the worker didn't answer within 120s";
    e.ui.wait("the failure", |ui| blocked_says(ui).as_deref() == Some(said));
    assert_eq!(e.shown(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(says(&mut e.ui), Some("Not saved"));
}

/// The file's lines end in CRLF, and Enter starts one after the first.
#[gpui_kit::test]
#[spec(
    "files/editing.md",
    "the-file-keeps-its-line-endings-where-nothing-was-typed-and-a-line-break-typed-or-pasted-is-written-as-its-first-line-ends"
)]
fn a_line_break_typed_in_a_crlf_file_is_saved_as_crlf(cx: &mut TestAppContext) {
    let file = "one\r\ntwo\r\nthree";
    let mut e = editing(cx, file);

    e.type_at_the_end_of(1, "");
    e.ui.press("enter");
    e.ui.input("new");
    e.ui.press("secondary-s");

    e.wait_for_the_save("the save", "one\r\nnew\r\ntwo\r\nthree");
    assert!(e.patch().contains("+new\r\n"), "{}", e.patch());
}

/// The text box's Outdent and Indent, on ⌘[ and ⌘], are left to Back and Forward in the lines, as the View menu shows
/// them. Going back leaves the lines, so what's typed is saved.
#[gpui_kit::test]
#[spec(
    "files/editing.md",
    "the-file-keeps-its-line-endings-where-nothing-was-typed-and-a-line-break-typed-or-pasted-is-written-as-its-first-line-ends"
)]
fn cmd_brackets_in_the_lines_go_back_and_forward(cx: &mut TestAppContext) {
    let file = "    one\n    two\n";
    let mut e = editing(cx, file);
    let showing = e.ui.view().selected().cloned().unwrap();
    let other = e.other.clone();
    e.ui.click(SharedString::from(format!("workspace-{other}")));
    e.ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other));
    e.ui.click(SharedString::from(format!("workspace-{showing}")));
    e.ui.wait("the file", |ui| shown_text(ui).as_deref() == Some(file));
    wait_for_the_keyboard_in_the_lines(&mut e.ui);
    e.type_at_the_end_of(1, "!");

    e.ui.press("secondary-[");

    e.ui.wait("the workspace before", |ui| ui.view().selected() == Some(&other));
    e.wait_for_the_save("the save as the lines are left", "    one!\n    two\n");
    e.ui.press("secondary-]");
    e.ui.wait("the file again", |ui| ui.view().selected() == Some(&showing));
    e.ui.wait("its lines", |ui| shown_text(ui).as_deref() == Some("    one!\n    two\n"));
    wait_for_the_keyboard_in_the_lines(&mut e.ui);
    e.ui.press("secondary-]");
    e.ui.frame();
    assert_eq!(e.shown(), "    one!\n    two\n", "not moved in");
}

#[gpui_kit::test]
#[spec(
    "menus.md",
    "the-file-menu-has-new-workspace-new-chat-new-terminal-add-project-close-chat-save-mark-as-unread-and-archive-workspace"
)]
#[spec("files/editing.md", "what-s-typed-is-saved-on-s-and-as-the-keyboard-leaves-the-lines")]
fn save_in_the_file_menu_saves_what_s_typed_and_is_greyed_out_where_nothing_can_be_typed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");

    assert!(enabled(&mut e.ui, "File", "Save"), "in the lines");
    choose(&mut e.ui, "File", "Save");
    e.wait_for_the_save("the save", &numbered(3).replace("line 1\n", "line 1!\n"));

    e.ui.click("all-file-notes.md");
    e.ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    assert!(!enabled(&mut e.ui, "File", "Save"), "in a Markdown file rendered");
    e.ui.click("sidebar-tab-changes");
    e.ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
    e.ui.click("file-src/lib.rs");
    e.ui.wait("the diff", |ui| ui.pane().is_some_and(|p| ui.cx.read_entity(&p, |p, _| p.diff.is_some())));
    assert!(!enabled(&mut e.ui, "File", "Save"), "in a diff");
}

#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn a_diff_and_a_markdown_file_rendered_can_t_be_typed_in(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.ui.click("all-file-notes.md");
    e.ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    e.ui.input("x");
    e.ui.press("secondary-s");
    assert!(rendered(&e.ui).is_some_and(|rendered| !rendered.contains('x')));

    e.ui.click("sidebar-tab-changes");
    e.ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
    e.ui.click("file-src/lib.rs");
    let diff = e.ui.cx.read_entity(&e.ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.file.clone())).unwrap();
    e.ui.wait("the diff", |ui| ui.cx.read_entity(&diff, |diff, _| diff.is_ready()));
    e.ui.input("x");
    e.ui.press("secondary-s");
    e.ui.press("secondary-a");

    assert_eq!(e.ui.cx.read_entity(&diff, FileDiff::selected_text).as_deref(), Some("mod app;"));
    assert_eq!(e.saves_made(), 0);
}

#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn an_empty_file_is_typed_in_and_saved(cx: &mut TestAppContext) {
    let mut e = editing(cx, "");

    e.ui.input("first\n");
    e.ui.press("secondary-s");

    e.wait_for_the_save("the save", "first\n");
}

/// Its source is typed in, and its rendering shows what was saved.
#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn a_markdown_file_s_source_is_typed_in_and_rendered_as_saved(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let notes = "# Notes\n";
    e.texts.write("notes.md", notes);
    e.ui.click("all-file-notes.md");
    e.ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    e.ui.click("file-source");
    wait_for_the_keyboard_in_the_lines(&mut e.ui);

    e.ui.press("end");
    e.ui.input(" and more");
    e.ui.click("file-preview");

    e.ui.wait("the rendering of what was saved", |ui| rendered(ui).as_deref() == Some("Notes and more"));
    assert_eq!(e.texts.text("notes.md").as_deref(), Some("# Notes and more\n"));
}

/// Its source is typed in, and its picture is drawn from what was saved.
#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn an_svg_s_source_is_typed_in_and_drawn_as_saved(cx: &mut TestAppContext) {
    let drawing = |width: u32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="30"/>"#);
    let texts = WorktreeTexts::default();
    texts.write("logo.svg", &drawing(40));
    let (_fake, mut ui, _) = browsing_on_a_fake_hub_with(cx, |world| {
        world.worktree.paths.push("logo.svg".to_string());
        world.worktree_texts = texts.clone();
    });
    let picture = |ui: &mut Ui<'_>| {
        let viewer = viewer(ui);
        ui.cx.update(|cx| viewer.read(cx).shown_image(cx)).map(|shown| shown.contains("50 × 30"))
    };
    ui.click("all-file-logo.svg");
    ui.wait("its picture", |ui| picture(ui).is_some());
    ui.click("file-source");
    wait_for_the_keyboard_in_the_lines(&mut ui);

    ui.press("secondary-a");
    ui.input(&drawing(50));
    ui.click("file-preview");

    ui.wait("the picture of what was saved", |ui| picture(ui) == Some(true));
    assert_eq!(texts.text("logo.svg"), Some(drawing(50)));
}
