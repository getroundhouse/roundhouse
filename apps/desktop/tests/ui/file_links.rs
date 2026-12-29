#![cfg(test)]

use desktop::sidebar_tabs::SidebarTab;
use gpui_kit::base::test_support::texts;
use gpui_kit::{
    AppContext as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, TestAppContext, point, px,
};
use protocol::model::{FileContents, SessionStatus, WorktreeFiles};
use scenes::support::chip;
use test_hub::events::{text, user_prompt};

use crate::all_files::{rendered, show_all_files, shown_text, viewer};
use crate::file_lines::lines;
use crate::support::{Ui, one_chat, open_on_the_chat};

const GUIDE: &str = "docs/guide/file guide.md";
const WORKER_PATH: &str = "/workspaces/ledger/docs/guide/file guide.md";

#[gpui_kit::test]
fn a_reply_opens_the_workers_file_at_a_range_and_the_preview_follows_links_from_that_file(cx: &mut TestAppContext) {
    let reply = "[file guide][guide]\n\n[guide]: </workspaces/ledger/docs/guide/file guide.md:113-117>";
    let events = vec![user_prompt("Where is it?"), text("msg-1", reply)];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let guide = format!(
        "[Read the notes](../notes.md#signals)\n\n[Top of source](<file guide.md:1-3>)\n\n{}The signal is clear.\n{}",
        "Another line.\n".repeat(108),
        "More to read.\n".repeat(100)
    );
    let notes = "[Timetable](https://example.org/timetable)\n\n[Missing file](/moved.txt)";
    for (path, text) in [(GUIDE, guide.as_str()), ("docs/notes.md", notes)] {
        hub.set_worktree_file(path, FileContents::Text { text: text.into(), version: None });
    }
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the reply's file chip", |ui| ui.has(chip(WORKER_PATH)));
    ui.hover(chip(WORKER_PATH));
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("tooltip-words"), Some(format!("{WORKER_PATH}:113-117")));
    ui.click(chip(WORKER_PATH));

    ui.wait("the linked file's source", |ui| shown_text(ui).as_deref() == Some(&guide) && ui.has("file-lines"));
    ui.wait("line 113 near the top with room to read on", |ui| {
        ui.cx.read_entity(&lines(ui), |lines, cx| {
            lines.in_view(cx).is_some_and(|rows| rows.contains(&112) && (112 - rows.start) * 3 < rows.len())
        })
    });
    crate::file_lines::wait_for_the_keyboard_in_the_lines(&mut ui);
    assert_eq!(ui.cx.read_entity(&lines(&ui), |lines, _| lines.marked()), Some(112..117));
    let place = ui.cx.read_entity(&lines(&ui), code_view::CodeView::scrolled);
    ui.press("escape");
    assert_eq!(ui.cx.read_entity(&lines(&ui), |lines, _| lines.marked()), None);
    assert_eq!(ui.cx.read_entity(&lines(&ui), code_view::CodeView::scrolled), place);
    assert_eq!(ui.cx.opened_url(), None);
    ui.click("file-preview");
    ui.wait("the guide rendered", |ui| rendered(ui).is_some());

    click_words(&mut ui, "Top of source");
    ui.wait("the same file in source at the top", |ui| {
        ui.has("file-lines")
            && ui.cx.read_entity(&lines(ui), |lines, cx| lines.in_view(cx).is_some_and(|rows| rows.contains(&0)))
    });
    assert_eq!(ui.cx.read_entity(&lines(&ui), |lines, _| lines.marked()), Some(0..3));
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
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree_file("docs/guide.txt", FileContents::Text { text: "Clear".into(), version: None });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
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
fn a_relative_link_above_the_worktree_reports_the_path_in_the_app(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Read the notes."), text("msg-1", "[notes](../other/notes.md)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the file link", |ui| ui.has(chip("../other/notes.md")));
    ui.click(chip("../other/notes.md"));
    ui.wait("the path that can't be opened", |ui| {
        ui.view().latest_error() == Some("../other/notes.md isn't in this worktree")
    });
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn a_folder_link_opens_the_folder_in_all_files_and_leaves_the_file_tab(cx: &mut TestAppContext) {
    let reply = "[the output](build/out/)";
    let events = vec![user_prompt("Where did it build?"), text("msg-1", reply)];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &["build"]));
    hub.set_worktree_folder("build", listed(&[], &["build/out"]));
    hub.set_worktree_folder("build/out", listed(&["build/out/app.txt"], &[]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let other = hub.chat(ui.view().selected().unwrap(), SessionStatus::Idle, Vec::new());
    ui.wait("the folder link and second chat", |ui| ui.has(chip("build/out/")) && ui.open_chats().contains(&other));
    let held = hub.wire().hold(|r| matches!(r, protocol::client::ClientRequest::WorkspaceFolderRead(_)));
    ui.click(chip("build/out/"));
    ui.wait("the folder lookup", |_| held.held() == 1);
    ui.show_chat(&other);
    held.let_go();
    ui.wait_for_commands();
    assert_eq!(marked(&ui), None, "a late reply mustn't reveal the folder in another chat");

    ui.show_chat(&chat);
    ui.click(chip("build/out/"));
    ui.wait("the folder open in All files", |ui| ui.has("all-file-build/out/app.txt"));
    let pane = ui.pane().unwrap();
    let (tab, file_tab) = ui.cx.read_entity(&pane, |pane, _| (pane.sidebar_tab(), pane.file_tab()));
    assert_eq!(tab, Some(SidebarTab::AllFiles));
    assert_eq!(file_tab, None, "a folder isn't opened as a file");
    assert_eq!(marked(&ui).as_deref(), Some("build/out"));
    assert_eq!(ui.view().latest_error(), None);
}

#[gpui_kit::test]
fn a_folder_link_scrolls_to_the_folder_and_opens_those_that_share_its_row(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where's the core?"), text("msg-1", "[the code](src/zz/)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    // Far more folders before it than the window shows, and one that holds only a folder, so the two share a row.
    let mut paths: Vec<String> = (0..200).map(|ix| format!("src/f{ix:03}/x.txt")).collect();
    paths.extend(["a.txt".to_string(), "src/zz/core/lib.rs".to_string()]);
    hub.set_worktree(WorktreeFiles { paths, folders: Vec::new(), truncated: false });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the folder link", |ui| ui.has(chip("src/zz/")));
    ui.click(chip("src/zz/"));

    ui.wait("the folder's file in view", |ui| ui.has("all-file-src/zz/core/lib.rs"));
    assert_eq!(marked(&ui).as_deref(), Some("src/zz"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_file_link_opens_the_folders_it_is_in(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where's the view?"), text("msg-1", "[the view](src/app/view.rs)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt", "src/app/view.rs"], &[]));
    let view = FileContents::Text { text: "fn view() {}".into(), version: None };
    hub.set_worktree_file("src/app/view.rs", view);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the file link", |ui| ui.has(chip("src/app/view.rs")));
    ui.click(chip("src/app/view.rs"));
    ui.wait("the file in the file tab", |ui| shown_text(ui).as_deref() == Some("fn view() {}"));

    show_all_files(&mut ui);
    ui.wait("its row", |ui| ui.has("all-file-src/app/view.rs"));
}

#[gpui_kit::test]
fn the_file_tab_in_front_marks_its_file_again_in_place_of_the_folder_a_link_opened(cx: &mut TestAppContext) {
    let events = vec![
        user_prompt("Where are they?"),
        text("msg-1", "[the view](src/app/view.rs)"),
        text("msg-2", "[the output](build/)"),
    ];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt", "src/app/view.rs"], &["build"]));
    hub.set_worktree_folder("build", listed(&["build/app.txt"], &[]));
    let view = FileContents::Text { text: "fn view() {}".into(), version: None };
    hub.set_worktree_file("src/app/view.rs", view);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the links", |ui| ui.has(chip("src/app/view.rs")) && ui.has(chip("build/")));
    ui.click(chip("src/app/view.rs"));
    ui.wait("the file in the file tab", |ui| shown_text(ui).as_deref() == Some("fn view() {}"));

    for back in ["show-file-tab", "all-file-src/app/view.rs"] {
        ui.show_chat(&chat);
        ui.click(chip("build/"));
        ui.wait("the folder marked", |ui| marked(ui).as_deref() == Some("build"));
        ui.click(back);
        ui.wait("the file marked again", |ui| marked(ui).as_deref() == Some("src/app/view.rs"));
    }
}

#[gpui_kit::test]
fn a_link_to_the_top_of_the_worktree_shows_all_files(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where is it?"), text("msg-1", "[the repository](./)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &[]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip("./")));
    ui.click(chip("./"));

    ui.wait("All files", |ui| ui.has("all-file-a.txt"));
    assert_eq!(ui.view().latest_error(), None);
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_link_to_an_empty_folder_opens_it(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where is it?"), text("msg-1", "[the logs](logs/)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &["logs"]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip("logs/")));
    ui.click(chip("logs/"));

    ui.wait("the folder marked", |ui| marked(ui).as_deref() == Some("logs"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_link_ending_in_a_slash_to_a_file_says_it_isn_t_a_folder(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where is it?"), text("msg-1", "[the notes](a.txt/)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &[]));
    hub.set_worktree_file("a.txt", FileContents::Text { text: "a".into(), version: None });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip("a.txt/")));
    ui.click(chip("a.txt/"));

    ui.wait("why", |ui| ui.view().latest_error() == Some("a.txt/ isn't a folder in this worktree"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_link_whose_folder_read_fails_says_so_rather_than_opening_it_as_a_file(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where did it build?"), text("msg-1", "[the output](build)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &["build"]));
    hub.set_worktree_folder("build", listed(&["build/app.txt"], &[]));
    let hangs_up = hub.wire().hangs_up_reading.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip("build")));
    hangs_up.arm();
    ui.click(chip("build"));

    ui.wait("why", |ui| ui.view().latest_error().is_some_and(|error| error.contains("open build")));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()), None);
}

#[gpui_kit::test]
fn a_file_the_list_doesn_t_hold_isn_t_scrolled_to_later(cx: &mut TestAppContext) {
    let events = vec![user_prompt("Where's the view?"), text("msg-1", "[the view](src/view.rs)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree(listed(&["a.txt"], &[]));
    let view = FileContents::Text { text: "fn view() {}".into(), version: None };
    hub.set_worktree_file("src/view.rs", view);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the file link", |ui| ui.has(chip("src/view.rs")));
    ui.click(chip("src/view.rs"));
    ui.wait("the file in the file tab", |ui| shown_text(ui).as_deref() == Some("fn view() {}"));

    show_all_files(&mut ui);
    let all_files = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.diff.as_ref().unwrap().all_files.clone());
    ui.wait("the reveal dropped", |ui| !ui.cx.read_entity(&all_files, |all, _| all.is_revealing()));
}

fn marked(ui: &Ui<'_>) -> Option<SharedString> {
    ui.cx.read_entity(&ui.pane().unwrap(), |pane, cx| pane.diff.as_ref()?.all_files.read(cx).marked())
}

fn listed(paths: &[&str], folders: &[&str]) -> WorktreeFiles {
    let strings = |names: &[&str]| names.iter().map(ToString::to_string).collect();
    WorktreeFiles { paths: strings(paths), folders: strings(folders), truncated: false }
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

#[gpui_kit::test]
fn an_outside_skill_opens_from_read_and_only_edit_file_enables_typing(cx: &mut TestAppContext) {
    use protocol::capability::calls::CallOutput;
    use test_hub::events::{read, typed_result};
    const PATH: &str = "/home/ada/.agents/skills/review/SKILL.md";
    let events = vec![
        user_prompt("What does this skill do?"),
        read("msg", "tool", PATH),
        typed_result("tool", CallOutput::Words { text: "Earlier notes".into() }, false),
    ];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let files = test_hub::WorktreeTexts::default();
    files.write(PATH, "# Current notes\n");
    hub.set_worktree_texts(files.clone());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the filename in Read", |ui| !ui.shown("call-file/").is_empty());
    let skill = ui.shown("call-file/").remove(0);
    ui.click(skill);
    ui.wait("the current skill", |ui| {
        ui.has("outside-edit") && rendered(ui).is_some_and(|s| s.contains("Current notes"))
    });
    assert_eq!(asked.count("workspace_folder_read"), 0);
    assert_eq!(marked(&ui), None);
    ui.click("file-source");
    ui.wait("the source", |ui| ui.has("file-lines"));
    assert!(!ui.cx.read_entity(&lines(&ui), |view, _| view.is_editable()));
    ui.click("file-preview");
    ui.click("outside-edit");
    ui.wait("editable source", |ui| ui.has("file-lines") && !ui.has("outside-edit"));
    crate::file_lines::wait_for_the_keyboard_in_the_lines(&mut ui);
    ui.press("end");
    ui.input(" updated");
    ui.show_chat(&chat);
    ui.wait("autosave to the same file", |_| files.text(PATH).as_deref() == Some("# Current notes updated\n"));
    ui.click("show-file-tab");
    ui.wait("still editable", |ui| ui.has("file-lines") && ui.cx.read_entity(&lines(ui), |view, _| view.is_editable()));
    ui.press("secondary-w");
    ui.wait("the tool call", |ui| !ui.shown("call-file/").is_empty());
    files.write(PATH, "[Nearby](other.md)\n\n[Website](https://example.org/)");
    let skill = ui.shown("call-file/").remove(0);
    ui.click(skill);
    ui.wait("the same file reopened read-only", |ui| ui.has("outside-edit"));
    let reads = asked.count("workspace_file_read");
    click_words(&mut ui, "Nearby");
    ui.wait_for_commands();
    assert_eq!(asked.count("workspace_file_read"), reads);
    assert_eq!(asked.count("workspace_folder_read"), 0);
    assert_eq!(ui.cx.opened_url(), None);
    click_words(&mut ui, "Website");
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://example.org/"));
    assert_eq!(asked.count("workspace_file_patch"), 1);
    assert_eq!(asked.last("workspace_file_patch").unwrap()["path"]["absolute"], PATH);
}

#[gpui_kit::test]
fn an_absolute_link_opens_the_worker_file_at_its_line_without_browsing_or_enabling_edits(cx: &mut TestAppContext) {
    let path = "/opt/docs/notes.md";
    let events = vec![user_prompt("Where?"), text("m", "[notes](file:///opt/docs/notes.md:2)")];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    hub.set_worktree_file(path, FileContents::Text { text: "# title\nnotes\n".into(), version: None });
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the chip", |ui| ui.has(chip(path)));
    ui.click(chip(path));
    ui.wait("read-only source", |ui| ui.has("outside-edit") && ui.has("file-lines"));
    assert!(!ui.has("add-comment-new-1"));
    assert_eq!(shown_text(&ui).as_deref(), Some("# title\nnotes\n"));
    assert_eq!(ui.cx.read_entity(&lines(&ui), |lines, _| lines.marked()), Some(1..2));
    assert!(!ui.cx.read_entity(&lines(&ui), |view, _| view.is_editable()));
    assert_eq!(asked.count("workspace_folder_read"), 0);
    crate::file_lines::wait_for_the_keyboard_in_the_lines(&mut ui);
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("# title\nnotes\n"));
    ui.press("backspace");
    assert_eq!(shown_text(&ui).as_deref(), Some("# title\nnotes\n"));
    ui.press("secondary-f");
    ui.input("notes");
    assert!(ui.has("find-bar"));
    assert_eq!(ui.cx.read_entity(&lines(&ui), code_view::CodeView::find_says).as_deref(), Some("1 of 1"));
    assert_eq!(asked.last("workspace_file_read").unwrap()["path"]["absolute"], path);
    assert_eq!(ui.cx.opened_url(), None);
    ui.press("escape");
    ui.show_chat(&chat);
    hub.set_worktree_file(path, FileContents::Text { text: "# new\nnotes\n".into(), version: None });
    ui.wait("the link again", |ui| ui.has(chip(path)));
    ui.click(chip(path));
    ui.wait("the current file", |ui| shown_text(ui).as_deref() == Some("# new\nnotes\n"));
    assert_eq!(asked.count("workspace_file_patch"), 0);
}
