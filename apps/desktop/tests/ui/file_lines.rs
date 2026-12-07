//! A file's lines in the file tab: what has the keyboard, finding in them and their scrollbar. They open on the fake hub
//! `all_files` browses.

#![cfg(test)]

use code_view::CodeView;
use desktop::file_view::FileView;
use gpui_kit::{AppContext as _, Entity, Focusable as _, ScrollDelta, TestAppContext, point};
use spec_link::spec;

use crate::all_files::{browsing_on_a_fake_hub, open_lib, rendered, shown_text, viewer};
use crate::menus::can_find;
use crate::support::{Ui, scrollbar_thumb_is_painted};

pub(crate) fn lines(ui: &Ui<'_>) -> Entity<CodeView> {
    ui.cx.read_entity(&viewer(ui), FileView::lines_shown).unwrap()
}

fn lines_have_the_keyboard(ui: &mut Ui<'_>) -> bool {
    let lines = lines(ui);
    ui.cx.update_window(ui.handle, |_, window, cx| lines.focus_handle(cx).is_focused(window)).unwrap()
}

/// So a key pressed goes through the lines' editor, which passes on what it doesn't take, such as ⌘F.
pub(crate) fn wait_for_the_keyboard_in_the_lines(ui: &mut Ui<'_>) {
    ui.wait("the file's lines to have the keyboard", lines_have_the_keyboard);
}

/// The composer isn't drawn while the file tab shows a file, so its lines take the keyboard. A right-click shows no
/// menu, as nowhere else in the app does, so the keyboard stays with them.
#[gpui_kit::test]
#[spec("files/lines.md", "the-lines-select-as-an-editor-s-do-and-c-copies-what-s-selected-tabs-and-all")]
fn a_file_s_lines_have_the_keyboard_once_it_shows_so_cmd_c_copies_from_them(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);
    ui.click("all-folder-src");
    ui.click("all-file-src/lib.rs");
    ui.wait("the file to show", |ui| shown_text(ui).as_deref() == Some("mod app;\n"));
    wait_for_the_keyboard_in_the_lines(&mut ui);

    ui.press("secondary-a");
    ui.press("secondary-c");

    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("mod app;\n"));
    ui.right_click("file-lines");
    assert!(lines_have_the_keyboard(&mut ui));
}

#[gpui_kit::test]
#[spec("files/lines.md", "f-opens-the-chat-s-find-bar-at-the-top-right-of-the-lines-over-them")]
fn cmd_f_finds_in_the_file_s_lines_and_is_greyed_out_while_markdown_shows_rendered(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);
    open_lib(&mut ui);
    wait_for_the_keyboard_in_the_lines(&mut ui);

    ui.press("secondary-f");
    ui.input("app");

    assert!(ui.has("find-bar"));
    assert_eq!(ui.cx.read_entity(&lines(&ui), CodeView::find_says).as_deref(), Some("1 of 1"));
    ui.click("all-file-notes.md");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    assert!(!can_find(&mut ui), "nothing to find in");
    ui.click("file-source");
    assert!(can_find(&mut ui), "its source has lines to find in");
}

#[gpui_kit::test]
#[spec("files/lines.md", "its-lines-are-numbered-and-highlighted-for-its-language", unconfirmed)]
fn a_long_file_s_lines_have_a_scrollbar(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);
    ui.click("all-file-long.md");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    ui.click("file-source");
    ui.scroll("file-lines", ScrollDelta::Lines(point(0., -3.)));

    let viewport = ui.bounds("file-lines");
    let painted = ui.cx.update_window(ui.handle, |_, window, cx| scrollbar_thumb_is_painted(window, viewport, cx));

    assert!(painted.unwrap());
}

/// The keyboard stays on what's drawn: the lines once a Markdown file's source is chosen, and the rendering once it is
/// again.
#[gpui_kit::test]
#[spec("files/lines.md", "the-keys-move-a-caret-through-the-lines-as-an-editor-s-do-and-the-view-follows-it")]
fn a_markdown_file_s_lines_have_the_keyboard_while_its_source_shows(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);
    ui.click("all-file-notes.md");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some());
    ui.wait("the file tab to have the keyboard", view_has_the_keyboard);

    ui.click("file-source");
    wait_for_the_keyboard_in_the_lines(&mut ui);
    ui.click("file-preview");

    ui.wait("the rendering to have it back", |ui| rendered(ui).is_some() && view_has_the_keyboard(ui));
}

fn view_has_the_keyboard(ui: &mut Ui<'_>) -> bool {
    let viewer = viewer(ui);
    ui.cx.update_window(ui.handle, |_, window, cx| viewer.focus_handle(cx).is_focused(window)).unwrap()
}
