//! File and Diff are two views of one workspace's comments. Exercise the actual editor and gutter in each.

#![cfg(test)]

use desktop::file_comments::Comments;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{DiffComment, DiffSide, FileContents, LineSpan, SessionStatus};
use scenes::support::chip;
use test_hub::events::{text, user_prompt};

use crate::all_files::{browsing_on_a_hub, open_lib, shown_text};
use crate::diff_lines::changed_on_a_hub;
use crate::diff_ranges::{drag, release};
use crate::file_lines::lines;
use crate::support::{Ui, one_chat, open_on_the_chat};

fn saved(ui: &Ui<'_>) -> Vec<DiffComment> {
    ui.cx.read_entity(&ui.pane().unwrap(), |pane, cx| pane.diff.as_ref().unwrap().review.read(cx).comments.clone())
}

#[gpui_kit::test]
fn an_unchanged_file_opened_at_a_link_accepts_a_range_without_touching_the_text(cx: &mut TestAppContext) {
    let path = "/workspaces/ledger/stations.txt";
    let events = vec![user_prompt("Where?"), text("msg-1", &format!("[Stations]({path}:2-4)"))];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let source = "North\nWest\nSouth\nEast\nCentral\n";
    hub.set_worktree_file("stations.txt", FileContents::Text { text: source.into(), version: None });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip(path)));
    ui.click(chip(path));
    ui.wait("the file", |ui| ui.has("file-lines") && shown_text(ui).as_deref() == Some(source));
    let marked = |ui: &Ui<'_>| ui.cx.read_entity(&lines(ui), |view, _| view.marked());
    assert_eq!(marked(&ui), Some(1..4));

    let start = ui.add_button(0, "new", 4).center();
    let end = ui.add_button(0, "new", 2).center();
    drag(&mut ui, start, end);
    ui.press("escape");
    release(&mut ui, end);
    assert!(!ui.has("save-comment"));

    drag(&mut ui, start, end);
    release(&mut ui, end);
    assert!(ui.has("save-comment"));
    assert_eq!(marked(&ui), None);
    assert!(ui.bounds("comment-draft").top() > start.y);
    ui.input("Are these in order?");
    ui.press("enter");
    ui.wait("a saved comment on unchanged lines", |ui| saved(ui).len() == 1);
    let comment = saved(&ui).remove(0);
    assert_eq!(comment.path, "stations.txt");
    assert_eq!(comment.side, DiffSide::New);
    assert_eq!(comment.range.unwrap().new, Some(LineSpan { first: 2, last: 4 }));
    assert_eq!(shown_text(&ui).as_deref(), Some(source));
    assert_eq!(ui.composer_text(), "");
    ui.click(SharedString::from(format!("add-to-chat-{}", comment.id)));
    ui.frame();
    assert_eq!(ui.composer_text(), "`stations.txt:2-4`: Are these in order?");
}

#[gpui_kit::test]
fn file_and_diff_share_a_draft_and_a_saved_comment_and_all_files_marks_its_closed_folder(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_hub(cx);
    open_lib(&mut ui);
    ui.click("add-comment-new-1");
    ui.input("Explain");
    ui.click("show-workspace-diff");
    ui.wait("the same draft on the diff", |ui| ui.has("diff-lines") && ui.has("save-comment"));
    let comments = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().unwrap().comments.clone());
    assert_eq!(ui.cx.read_entity(&comments, Comments::writing).unwrap().text, "Explain");
    ui.click("save-comment");
    ui.wait("one saved comment", |ui| saved(ui).len() == 1);
    let id = saved(&ui).remove(0).id;
    ui.click("show-current-file");
    ui.wait("the comment on the current file", |ui| {
        ui.has("file-lines") && ui.has(SharedString::from(format!("comment-actions-{id}")))
    });
    ui.click("sidebar-tab-all-files");
    ui.wait("a mark on the file", |ui| ui.has("comments-src/lib.rs"));
    ui.click("all-folder-src");
    assert!(ui.has("comments-src"));
    ui.pick_item(&format!("comment-actions-{id}"), "Edit");
    ui.input(" this");
    ui.press("enter");
    ui.wait("a single edited comment", |ui| saved(ui).iter().any(|c| c.id == id && c.text == "Explain this"));
    ui.pick_item(&format!("comment-actions-{id}"), "Delete");
    ui.wait("the folder mark to disappear", |ui| saved(ui).is_empty() && !ui.has("comments-src"));
}

#[gpui_kit::test]
fn a_range_ending_on_a_deletion_shows_in_file_only_if_it_includes_current_lines(cx: &mut TestAppContext) {
    let patch = "diff --git a/stops.txt b/stops.txt
--- a/stops.txt
+++ b/stops.txt
@@ -1,3 +1,2 @@
 North
-West
 South
";
    let (hub, mut ui, diff, _) = changed_on_a_hub(cx, patch, &[("stops.txt", "North\nWest\nSouth\n".into())]);
    hub.set_worktree_file("stops.txt", FileContents::Text { text: "North\nSouth\n".into(), version: None });
    ui.open_diff_of(&diff, "stops.txt");
    ui.click("diff-unified");
    ui.click("add-comment-old-2");
    ui.input("Removed only");
    ui.press("enter");
    ui.wait("the removed line's comment", |ui| saved(ui).len() == 1);
    let removed = saved(&ui).remove(0).id;
    let start = ui.add_button(0, "new", 1).center();
    let end = ui.add_button(0, "old", 2).center();
    drag(&mut ui, start, end);
    release(&mut ui, end);
    ui.input("Both lines");
    ui.press("enter");
    ui.wait("both comments in the diff", |ui| saved(ui).len() == 2);
    let mixed = saved(&ui).into_iter().find(|c| c.id != removed).unwrap();
    assert_eq!(mixed.side, DiffSide::Old);
    ui.click("show-current-file");
    let actions = SharedString::from(format!("comment-actions-{}", mixed.id));
    ui.wait("the range on the surviving line", |ui| ui.has("file-lines") && ui.has(actions.clone()));
    assert!(!ui.has(SharedString::from(format!("comment-actions-{removed}"))));
    assert!(ui.bounds(actions).top() < ui.add_button(0, "new", 2).top());
}
