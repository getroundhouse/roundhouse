#![cfg(test)]

use client_core::fake_hub::events::{text, user_prompt};
use gpui_kit::base::test_support::texts;
use gpui_kit::{
    AppContext as _, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, point, px,
};
use protocol::model::{FileContents, SessionStatus};

use crate::all_files::{rendered, shown_text, viewer};
use crate::file_lines::lines;
use crate::support::{Ui, one_chat, open_on_the_chat};

const GUIDE: &str = "docs/guide/file guide.md";
const WORKER_PATH: &str = "/workspaces/ledger/docs/guide/file guide.md";

fn chip(path: &str) -> ElementId {
    ElementId::NamedInteger(format!("file-link/{path}").into(), 0)
}

#[gpui_kit::test]
fn a_reply_opens_the_workers_file_at_its_line_and_the_preview_follows_links_from_that_file(cx: &mut TestAppContext) {
    let reply = "[file guide][guide]\n\n[guide]: </workspaces/ledger/docs/guide/file guide.md:113>";
    let events = vec![user_prompt("Where is it?"), text("msg-1", reply)];
    let (mut world, chat) = one_chat(SessionStatus::Idle, events);
    let guide = format!(
        "[Read the notes](../notes.md#signals)\n\n[Top of source](<file guide.md:1>)\n\n{}The signal is clear.",
        "Another line.\n".repeat(108)
    );
    let notes = "[Timetable](https://example.org/timetable)\n\n[Missing file](/moved.txt)";
    for (path, text) in [(GUIDE, guide.as_str()), ("docs/notes.md", notes)] {
        world.worktree_files.insert(path.to_string(), FileContents::Text { text: text.into(), version: None });
    }
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the reply's file chip", |ui| ui.has(chip(WORKER_PATH)));
    ui.click(chip(WORKER_PATH));

    ui.wait("the linked file's source", |ui| shown_text(ui).as_deref() == Some(&guide) && ui.has("file-lines"));
    ui.wait("line 113 in view", |ui| {
        ui.cx.read_entity(&lines(ui), |lines, cx| lines.in_view(cx).is_some_and(|rows| rows.contains(&112)))
    });
    assert_eq!(ui.cx.opened_url(), None);
    ui.click("file-preview");
    ui.wait("the guide rendered", |ui| rendered(ui).is_some());

    click_words(&mut ui, "Top of source");
    ui.wait("the same file in source at the top", |ui| {
        ui.has("file-lines")
            && ui.cx.read_entity(&lines(ui), |lines, cx| lines.in_view(cx).is_some_and(|rows| rows.contains(&0)))
    });
    ui.click("file-preview");
    click_words(&mut ui, "Read the notes");
    ui.wait("the linked notes rendered", |ui| rendered(ui).as_deref() == Some("Timetable\n\nMissing file"));
    let marked = ui.cx.read_entity(&ui.pane().unwrap(), |pane, cx| pane.diff.as_ref()?.all_files.read(cx).marked());
    assert_eq!(marked.as_deref(), Some("docs/notes.md"));
    assert_eq!(ui.cx.opened_url(), None);

    click_words(&mut ui, "Timetable");
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://example.org/timetable"));
    click_words(&mut ui, "Missing file");
    ui.wait("the file tab to show the missing file", |ui| {
        ui.cx.read_entity(&viewer(ui), |view, _| view.unshown_reason()).as_deref() == Some("This file isn't there now")
    });
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()).as_deref(), Some("moved.txt"));
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://example.org/timetable"));
}

#[gpui_kit::test]
fn a_file_chip_can_be_selected_as_its_words_and_opens_only_on_a_click(cx: &mut TestAppContext) {
    let reply = "[the guide](docs/guide.txt) explains the signals.";
    let events = vec![user_prompt("Read the guide."), text("msg-1", reply)];
    let (mut world, chat) = one_chat(SessionStatus::Idle, events);
    world.worktree_files.insert("docs/guide.txt".into(), FileContents::Text { text: "Clear".into(), version: None });
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the explicit link", |ui| ui.has(chip("docs/guide.txt")));
    let bounds = ui.bounds(chip("docs/guide.txt"));
    let end = point(bounds.left() + px(1.0), bounds.center().y);
    let from = point(bounds.right() + px(50.0), end.y);
    let button = MouseButton::Left;
    ui.send(MouseDownEvent { button, position: from, click_count: 1, ..Default::default() });
    ui.send(MouseMoveEvent { position: end, pressed_button: Some(button), ..Default::default() });
    ui.send(MouseUpEvent { button, position: end, click_count: 1, ..Default::default() });
    ui.press("secondary-c");
    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.starts_with("the guide"), "{copied:?}");
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.file_tab()), None);
    ui.click(chip("docs/guide.txt"));
    ui.wait("the guide in the file tab", |ui| shown_text(ui).as_deref() == Some("Clear"));
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn a_link_outside_the_workers_worktree_reports_the_path_in_the_app(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Read the notes."), text("msg-1", "[notes](../other/notes.md)")];
    let (world, chat) = one_chat(SessionStatus::Idle, events);
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the file link", |ui| ui.has(chip("../other/notes.md")));
    ui.click(chip("../other/notes.md"));
    ui.wait("the path that can't be opened", |ui| {
        ui.view().error.as_deref() == Some("../other/notes.md isn't a file in this worktree")
    });
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
    assert_eq!(ui.cx.opened_url(), None);
}

/// Each link is a paragraph, so its first word is at the painted line's start.
pub(crate) fn click_words(ui: &mut Ui<'_>, words: &str) {
    let mut at = None;
    ui.wait(words, |ui| {
        at = ui
            .cx
            .update_window(ui.handle, |_, window, _| {
                let text = texts(window).into_iter().find(|text| text.visible() && text.text() == words)?;
                Some(point(text.bounds().left() + px(3.0), text.bounds().center().y))
            })
            .unwrap();
        at.is_some()
    });
    ui.click_at(at.unwrap());
}
