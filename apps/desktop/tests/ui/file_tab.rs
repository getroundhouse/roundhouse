//! The file tab, which shows the diff of a file clicked in Changes. These open on a fake hub holding a made-up diff.

#![cfg(test)]

use desktop::workspace_pane::Showing;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Modifiers, MouseMoveEvent, SharedString, TestAppContext, point, px};

use crate::changes::{file_tab, reviewing_on_a_fake_hub, reviewing_on_a_fake_hub_that_changes, show, showing};
use crate::support::Ui;

#[spec_link::spec(
    "diff/file-tab.md",
    "clicking-a-file-in-changes-shows-its-diff-in-the-file-tab-which-is-the-leftmost-of-the-workspace-s-tabs"
)]
#[gpui_kit::test]
fn each_file_clicked_shows_in_the_same_file_tab(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = reviewing_on_a_fake_hub(cx);
    let chats = ui.open_chats();

    ui.open_diff_of(&diff, "a.txt");
    assert_eq!((showing(&ui), file_tab(&ui).as_deref()), (Showing::File, Some("a.txt")));
    ui.open_diff_of(&diff, "src/lib.rs");

    assert_eq!((showing(&ui), file_tab(&ui).as_deref()), (Showing::File, Some("src/lib.rs")));
    assert_eq!(ui.open_chats(), chats, "it's a file tab, and opens no chat");
}

#[spec_link::spec(
    "diff/file-tab.md",
    "the-file-tab-covers-the-chat-and-its-composer-until-you-click-a-chat-s-tab-and-stays-open-behind-the-chats-until-you-close-it"
)]
#[gpui_kit::test]
fn the_file_tab_stays_behind_a_chat_until_its_closed(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = reviewing_on_a_fake_hub(cx);
    let chats = ui.open_chats();
    ui.open_diff_of(&diff, "a.txt");
    assert!(!ui.has("composer"), "the file tab covers the chat's composer");

    ui.click(SharedString::from(format!("chat-{}", chats[0])));
    assert_eq!((showing(&ui), file_tab(&ui).as_deref()), (Showing::Chat, Some("a.txt")));
    assert!(ui.has("composer"), "and the chat's tab shows it again");
    ui.click("show-file-tab");
    assert_eq!(showing(&ui), Showing::File);

    ui.press("secondary-w");

    assert_eq!((showing(&ui), file_tab(&ui)), (Showing::Chat, None));
    assert!(!ui.has("show-file-tab"));
    assert_eq!(ui.open_chats(), chats, "Cmd-W closed the file tab rather than the chat behind it");
}

/// The file tab is first, so it's in the same place however many chats are open.
#[spec_link::spec(
    "diff/file-tab.md",
    "the-file-tab-covers-the-chat-and-its-composer-until-you-click-a-chat-s-tab-and-stays-open-behind-the-chats-until-you-close-it"
)]
#[spec_link::spec(
    "diff/file-tab.md",
    "clicking-a-file-in-changes-shows-its-diff-in-the-file-tab-which-is-the-leftmost-of-the-workspace-s-tabs"
)]
#[gpui_kit::test]
fn the_file_tab_comes_before_the_chats(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = reviewing_on_a_fake_hub(cx);
    let chats = ui.open_chats();
    assert_eq!(chats.len(), 2);
    ui.open_diff_of(&diff, "a.txt");

    let left = |ui: &mut Ui<'_>, id: SharedString| {
        ui.frame();
        ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds().left()).unwrap()
    };
    let file_tab = left(&mut ui, "show-file-tab".into());
    for chat in &chats {
        let chat_tab = left(&mut ui, format!("chat-{chat}").into());
        assert!(file_tab < chat_tab, "the file tab, at {file_tab:?}, is left of chat {chat}, at {chat_tab:?}");
    }

    ui.press("ctrl-tab");
    assert_eq!((showing(&ui), ui.active_chat()), (Showing::Chat, chats[0].clone()), "the first chat follows it");
    ui.press("ctrl-shift-tab");
    assert_eq!(showing(&ui), Showing::File, "and goes back to it");
    ui.show_chat(&chats[1]);
    ui.press("ctrl-tab");
    assert_eq!(showing(&ui), Showing::File, "the last chat wraps around to it");
}

/// The composer isn't drawn while the file tab shows, so the diff has to get the focus.
#[gpui_kit::test]
fn the_window_keys_work_on_the_file_tab_after_coming_back_to_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, other) = reviewing_on_a_fake_hub(cx);
    let reviewed = ui.view().selected().cloned().unwrap();
    ui.open_diff_of(&diff, "a.txt");
    show(&mut ui, &other);

    show(&mut ui, &reviewed);
    assert_eq!(showing(&ui), Showing::File);
    ui.press("ctrl-tab");

    assert_eq!(showing(&ui), Showing::Chat, "Ctrl-Tab moved on from the file tab");
}

/// A file git renamed, from its own lines.
const RENAMED: &str = "diff --git a/old.txt b/docs/new.txt
similarity index 50%
rename from old.txt
rename to docs/new.txt
index 1111111..2222222 100644
--- a/old.txt
+++ b/docs/new.txt
@@ -1 +1 @@
-one
+two
";

#[spec_link::spec(
    "diff/file-tab.md",
    "the-file-bar-along-the-top-of-the-file-tab-names-the-file-with-its-folders-before-its-name-and-says-what-a-renamed-file-was-called"
)]
#[gpui_kit::test]
fn the_bar_says_what_a_renamed_file_was_called_and_copies_its_path_while_the_pointer_is_on_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = reviewing_on_a_fake_hub_that_changes(cx, RENAMED);
    ui.open_diff_of(&diff, "docs/new.txt");
    let copy_shown = |ui: &mut Ui<'_>| match &ui.labelled("Copy path")[..] {
        [copy] => copy.visible(),
        found => panic!("{} buttons to copy the path", found.len()),
    };
    let moved = |ui: &mut Ui<'_>, position| {
        ui.send(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() });
    };
    let was = ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).and_then(|file| file.old_path().cloned()));
    assert_eq!(was.as_deref(), Some("old.txt"), "what the bar says it was called");

    moved(&mut ui, point(px(1.), px(1.)));
    assert!(!copy_shown(&mut ui), "hidden while the pointer is off the bar");
    let bar = ui.bounds(look::Region::FileBar.id());
    moved(&mut ui, bar.center());
    assert!(copy_shown(&mut ui), "and shown while it's on it");
    ui.click_labelled("Copy path", 0);

    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("docs/new.txt"));
}
