//! The bar over an open file.

#![cfg(test)]

use gpui_kit::{AppContext as _, Pixels, TestAppContext, px, size};
use look::Region;
use protocol::event::EventBody;
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus};
use scenes::support::chip;
use test_hub::events::{text, user_prompt};

use crate::all_files::viewer;
use crate::images::{png, read_as_image};
use crate::support::{BASE_COMMIT, Ui, one_chat, open_on_changes, open_on_the_chat};

const WORKTREE: &str = "/workspaces/ledger/";
const SHORT: &str = "notes.txt";

fn deep(name: &str) -> String {
    format!("{}{name}", "a-folder-with-a-long-name/".repeat(12))
}

fn link(message: &str, path: &str) -> EventBody {
    text(message, &format!("[{message}]({WORKTREE}{path})"))
}

fn open(ui: &mut Ui<'_>, path: &str) {
    let link = format!("{WORKTREE}{path}");
    ui.wait("the reply's link", |ui| ui.has(chip(&link)));
    ui.click(chip(&link));
    ui.wait("the file's bar", |ui| {
        ui.has("file-path") && ui.cx.read_entity(&viewer(ui), |viewer, _| viewer.path() == Some(path))
    });
}

/// A card that only said again what the bar shows would say nothing.
#[gpui_kit::test]
fn a_path_the_bar_cuts_short_has_a_card_under_the_pointer_and_one_that_fits_has_none(cx: &mut TestAppContext) {
    let (deep, long) = (deep("notes.txt"), format!("{}.txt", "a-name-with-no-folder-".repeat(20)));
    let said = [link("first", &deep), link("second", SHORT), link("third", &long)];
    let events = [user_prompt("Where are they?")].into_iter().chain(said).collect();
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    for path in [SHORT, deep.as_str(), long.as_str()] {
        hub.set_worktree_file(path, FileContents::Text { text: path.into(), version: None });
    }
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    open(&mut ui, &deep);
    ui.hover("file-path");
    ui.wait_out_a_tooltip();
    assert!(ui.has(Region::FilePath.id()));

    ui.show_chat(&chat);
    open(&mut ui, SHORT);
    ui.hover("file-path");
    ui.wait_out_a_tooltip();
    assert!(!ui.has(Region::FilePath.id()));

    ui.show_chat(&chat);
    open(&mut ui, &long);
    ui.hover("file-path");
    ui.wait_out_a_tooltip();
    assert!(ui.has(Region::FilePath.id()), "a name cut short, with no folder to give way for it");
}

/// Whether the image's kind and size show at this width, and how wide its name is. What's said shows only in the room
/// it's laid over, which cuts off the line it wraps to, so anything partly in it is cut.
fn left_at(ui: &mut Ui<'_>, width: f32) -> (bool, Pixels) {
    ui.cx.simulate_window_resize(ui.handle, size(px(width), px(800.0)));
    let (room, said) = (ui.bounds("file-said-room"), ui.bounds("file-said"));
    let whole = room.left() <= said.left()
        && said.right() <= room.right()
        && room.top() <= said.top()
        && said.bottom() <= room.bottom();
    assert_eq!(whole, room.intersects(&said), "cut partway at {width}: {said:?} in {room:?}");
    (whole, ui.bounds("file-name").size.width)
}

/// What's said leaves whole, since half of it says nothing, and the name is what the bar is for. The zoom stays, with
/// the switch that changes it.
#[gpui_kit::test]
fn a_narrowing_bar_drops_what_it_says_whole_and_keeps_the_name_whole_meanwhile(cx: &mut TestAppContext) {
    let deep = deep("shot.png");
    let (hub, chat) = one_chat(SessionStatus::Idle, vec![user_prompt("Where is it?"), link("first", &deep)]);
    hub.set_worktree_file(&deep, read_as_image(&png(40, 30)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    open(&mut ui, &deep);
    ui.wait("the image", |ui| ui.cx.read_entity(&viewer(ui), |viewer, cx| viewer.shown_image(cx).is_some()));

    let seen: Vec<_> = (0..=34_u8).map(|step| left_at(&mut ui, 1900.0 - 50.0 * f32::from(step))).collect();

    let mut said: Vec<_> = seen.iter().map(|(said, _)| *said).collect();
    said.dedup();
    assert_eq!(said, [true, false], "{seen:?}");
    let whole = seen[0].1;
    assert!(seen.iter().all(|(said, name)| !said || *name == whole), "{seen:?}");
    assert!(ui.has(image_view::ZOOM_SAID_ID));
}

/// A path with more to it than its half of the bar holds stops short of the first of them.
#[gpui_kit::test]
fn a_diff_s_long_path_keeps_clear_of_its_controls(cx: &mut TestAppContext) {
    let deep = deep("notes.txt");
    let patch = format!("diff --git a/{deep} b/{deep}\n--- a/{deep}\n+++ b/{deep}\n@@ -1 +1 @@\n-one\n+two\n");
    let (_hub, mut ui, diff, _) = open_on_changes(cx, |hub, workspace| {
        hub.set_diff(workspace, GitDiff { base_commit: CommitId::from(BASE_COMMIT), patch, truncated: false });
    });
    ui.open_diff_of(&diff, &deep);
    ui.wait("the diff's bar", |ui| ui.has("diff-whole-file") && ui.has("copy-file-path"));

    let (copy, first) = (ui.bounds("copy-file-path"), ui.bounds("diff-whole-file"));
    assert!(
        first.left() - copy.right() >= px(24.0),
        "the path's side ends at {copy:?}, the controls start at {first:?}"
    );
}

/// Someone going back and forth clicks the same spot each time, whatever a view leaves out of the bar.
#[gpui_kit::test]
fn file_and_diff_stay_put_in_every_view_of_a_markdown_file(cx: &mut TestAppContext) {
    let text = |text: &str| FileContents::Text { text: text.into(), version: None };
    let patch = "diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n@@ -1 +1 @@\n-One.\n+Two.\n";
    let (_hub, mut ui, diff, _) = open_on_changes(cx, |hub, workspace| {
        let base_commit = CommitId::from(BASE_COMMIT);
        hub.set_diff(workspace, GitDiff { base_commit, patch: patch.into(), truncated: false });
        hub.set_base_file("notes.md", text("One.\n"));
        hub.set_worktree_file("notes.md", text("Two.\n"));
    });
    ui.open_diff_of(&diff, "notes.md");

    let views = ["diff-unified", "diff-split", "diff-rendered", "show-current-file", "file-source", "file-preview"];
    let places = views.map(|view| {
        ui.wait(view, |ui| ui.has(view));
        ui.click(view);
        (view, ui.bounds("show-workspace-diff"))
    });

    assert!(places.iter().all(|(_, place)| *place == places[0].1), "{places:?}");
}
